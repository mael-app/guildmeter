//! Finds how much activity one Guildmeter instance supports.

use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode},
    sync::Arc,
    time::Duration,
};

use loadtest::{
    Error, FakeDiscord, Guildmeter,
    scenario::{CHANNELS, GUILDS, MEMBERS, Scenario},
};
use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::time::{Instant, interval, sleep, timeout};

const TOKEN: &str = "load-test";
const SEED: u64 = 1;
const FIRST_RATE: u64 = 1000;
const STEP: Duration = Duration::from_secs(10);
/// Rates tried between the last supported one and the first that is not.
const REFINEMENTS: u32 = 3;
const SMOKE_RATE: u64 = 2000;
const SMOKE_STEP: Duration = Duration::from_secs(20);
const MAX_DELAY: Duration = Duration::from_secs(1);
/// How long a bot that fell behind gets to catch up before the next step.
const CATCH_UP: Duration = Duration::from_secs(30);
/// Above this share of a core, a shortfall comes from the single-threaded bot. It slows
/// the generator down by not reading, so the shortfall alone does not tell them apart.
const SATURATED: f64 = 0.9;
const PING_INTERVAL: Duration = Duration::from_millis(100);
const SCRAPE_INTERVAL: Duration = Duration::from_secs(5);

const README: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../README.md");
const START: &str = "<!-- benchmark:start -->\n";
const END: &str = "<!-- benchmark:end -->";

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Error> {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (smoke, update_readme) = match args[..] {
        [] => (false, false),
        ["--smoke"] => (true, false),
        ["--update-readme"] => (false, true),
        _ => return Err("usage: loadtest [--smoke | --update-readme]".into()),
    };
    if cfg!(debug_assertions) {
        return Err("run with --release, or the figures mean nothing".into());
    }

    let mut bench = Bench::start().await?;
    if smoke {
        let step = bench.step(SMOKE_RATE, SMOKE_STEP).await?;
        return match step.failure {
            None => Ok(()),
            Some(failure) => Err(failure.to_string().into()),
        };
    }
    let report = report(&bench.search().await?);
    println!("{report}");
    if update_readme {
        write_readme(&report)?;
    }
    Ok(())
}

struct Bench {
    scenario: Scenario,
    discord: Arc<FakeDiscord>,
    bot: Arc<Guildmeter>,
    system: System,
    pid: Pid,
}

struct Step {
    rate: u64,
    /// Share of one core.
    cpu: f64,
    memory: u64,
    p99: Duration,
    failure: Option<Failure>,
}

enum Failure {
    /// The bot was too slow.
    Bot(String),
    /// The bot kept up, but the events could not be produced fast enough.
    Generator,
}

struct Outcome {
    first: Step,
    best: Step,
    generator_limited: bool,
}

impl Bench {
    async fn start() -> Result<Self, Error> {
        let status = Command::new(env!("CARGO"))
            .args(["build", "--release", "--locked", "--package", "guildmeter"])
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
            .status()?;
        if !status.success() {
            return Err("cannot build Guildmeter".into());
        }
        let scenario = Scenario::new(SEED);
        let discord = FakeDiscord::start("127.0.0.1:0", TOKEN, scenario.guilds()).await?;
        let binary = env::current_exe()?.with_file_name("guildmeter");
        let bot = Guildmeter::start(binary, &discord, TOKEN).await?;
        discord.sessions(1).await?;
        discord.ping().await?.await?;
        let pid = Pid::from_u32(bot.pid().ok_or("Guildmeter stopped")?);
        Ok(Self {
            scenario,
            discord: Arc::new(discord),
            bot: Arc::new(bot),
            system: System::new(),
            pid,
        })
    }

    /// Doubles the rate until a step fails, then narrows it down.
    async fn search(&mut self) -> Result<Outcome, Error> {
        let first = self.step(FIRST_RATE, STEP).await?;
        if let Some(failure) = &first.failure {
            return Err(format!("failed at the lowest rate: {failure}").into());
        }
        let mut best = None;
        let mut rate = FIRST_RATE;
        let mut generator_limited;
        loop {
            rate *= 2;
            let step = self.step(rate, STEP).await?;
            generator_limited = matches!(step.failure, Some(Failure::Generator));
            if step.failure.is_some() {
                break;
            }
            best = Some(step);
        }
        let mut best = best.ok_or("failed at the second rate")?;
        for _ in 0..REFINEMENTS {
            let middle = best.rate.midpoint(rate);
            let step = self.step(middle, STEP).await?;
            if step.failure.is_some() {
                generator_limited = matches!(step.failure, Some(Failure::Generator));
                rate = middle;
            } else {
                best = step;
            }
        }
        Ok(Outcome {
            first,
            best,
            generator_limited,
        })
    }

    async fn step(&mut self, rate: u64, length: Duration) -> Result<Step, Error> {
        let bot = self.bot.clone();
        let scraper = tokio::spawn(async move {
            let mut timer = interval(SCRAPE_INTERVAL);
            loop {
                timer.tick().await;
                let _ = bot.metrics().await;
            }
        });
        let (cpu_before, _) = self.usage()?;
        let start = Instant::now();
        let (mut sent, mut pings, mut next_ping) = (0, Vec::new(), start);
        while start.elapsed() < length {
            let due = (start.elapsed().as_secs_f64() * rate as f64) as u64;
            // Small batches, so that pings go out on time.
            let batch = (due - sent).min(200);
            for _ in 0..batch {
                let (kind, data) = self.scenario.next_event();
                self.discord.send(kind, data).await?;
            }
            sent += batch;
            if Instant::now() >= next_ping {
                // A bot that reads too slowly holds back sending: count that as delay too.
                let late = start.elapsed().as_secs_f64() - sent as f64 / rate as f64;
                let late = Duration::from_secs_f64(late.max(0.0));
                pings.push((late, self.discord.ping().await?));
                next_ping += PING_INTERVAL;
            }
            if sent >= due {
                sleep(Duration::from_millis(1)).await;
            }
        }
        let elapsed = start.elapsed();
        let (cpu_after, memory) = self.usage()?;
        scraper.abort();

        pings.push((Duration::ZERO, self.discord.ping().await?));
        let mut delays = Vec::new();
        for (late, ping) in pings {
            let delay = timeout(CATCH_UP, ping).await;
            delays.push(late + delay.map_err(|_| "the bot stopped responding")??);
        }
        delays.sort();
        let worst = delays[delays.len() - 1];
        let p99 = delays[(delays.len() - 1) * 99 / 100];

        let mut errors = Vec::new();
        for _ in 0..10 {
            errors = self.scenario.verify(&self.bot.metrics().await?);
            if errors.is_empty() {
                break;
            }
            sleep(MAX_DELAY / 10).await;
        }
        let cpu = (cpu_after - cpu_before) as f64 / elapsed.as_millis() as f64;
        let achieved = sent as f64 / elapsed.as_secs_f64();
        let failure = if let Some(error) = errors.first() {
            let count = errors.len();
            return Err(format!("{count} wrong figures at {rate} events/s, first: {error}").into());
        } else if worst > MAX_DELAY {
            Some(Failure::Bot(format!("{worst:.1?} behind")))
        } else if achieved < 0.99 * rate as f64 {
            Some(if cpu > SATURATED {
                Failure::Bot(format!("saturated at {achieved:.0} events/s"))
            } else {
                Failure::Generator
            })
        } else {
            None
        };
        let step = Step {
            rate,
            cpu,
            memory,
            p99,
            failure,
        };
        eprintln!(
            "{rate:>7} events/s: {:.0}% CPU, {} MiB, delay p99 {:.1?} max {worst:.1?}, {}",
            step.cpu * 100.0,
            memory >> 20,
            p99,
            step.failure
                .as_ref()
                .map_or("ok".into(), Failure::to_string),
        );
        Ok(step)
    }

    /// CPU time in milliseconds, and memory in bytes.
    fn usage(&mut self) -> Result<(u64, u64), Error> {
        self.system
            .refresh_processes(ProcessesToUpdate::Some(&[self.pid]), true);
        let process = self.system.process(self.pid).ok_or("Guildmeter stopped")?;
        Ok((process.accumulated_cpu_time(), process.memory()))
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bot(reason) => f.write_str(reason),
            Self::Generator => f.write_str("the generator could not keep up"),
        }
    }
}

fn report(outcome: &Outcome) -> String {
    let Outcome { first, best, .. } = outcome;
    let mut system = System::new_all();
    system.refresh_cpu_all();
    let cpu = system
        .cpus()
        .first()
        .map_or("unknown CPU", |cpu| cpu.brand().trim());
    let row = |name: &str, value: &dyn Fn(&Step) -> String| {
        format!("| {name} | {} | {} |\n", value(first), value(best))
    };
    let limit = if outcome.generator_limited {
        "\nThe load generator, not Guildmeter, was the limit: the real maximum is higher.\n"
    } else {
        ""
    };
    format!(
        "One instance supports **{max} events per second** without losing any or falling more \
         than a second behind.\n\n\
         | | {low} events/s | {max} events/s |\n| --- | --- | --- |\n{}{}{}{limit}\n\
         Guildmeter {version} on {cpu}, {cores} cores, {memory} GiB of memory, {os}. \
         Simulated activity: {GUILDS} servers, {channels} channels and {members} members on one \
         shard, with 80% messages, 15% reactions and 5% voice changes. Discord's network is not \
         simulated.\n",
        row("CPU (one core = 100%)", &|s| format!(
            "{:.0}%",
            s.cpu * 100.0
        )),
        row("Memory", &|s| format!("{} MiB", s.memory >> 20)),
        row("Delay (99th percentile)", &|s| format!(
            "{:.1} ms",
            s.p99.as_secs_f64() * 1000.0
        )),
        max = thousands(best.rate),
        low = thousands(first.rate),
        version = guildmeter_version(),
        cores = system.cpus().len(),
        memory = system.total_memory() >> 30,
        os = System::long_os_version().unwrap_or_else(|| "unknown system".into()),
        channels = thousands((GUILDS * CHANNELS) as u64),
        members = thousands((GUILDS * MEMBERS) as u64),
    )
}

fn guildmeter_version() -> String {
    let manifest = include_str!("../../Cargo.toml");
    let version = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = "));
    version.unwrap_or_default().trim_matches('"').to_owned()
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn write_readme(report: &str) -> Result<(), Error> {
    let path = Path::new(README);
    let readme = fs::read_to_string(path)?;
    let (before, rest) = readme
        .split_once(START)
        .ok_or("README has no start marker")?;
    let (_, after) = rest.split_once(END).ok_or("README has no end marker")?;
    fs::write(path, format!("{before}{START}{report}{END}{after}"))?;
    Ok(())
}
