FROM rust:1.100-slim-trixie AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked --package guildmeter

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /src/target/release/guildmeter /usr/local/bin/guildmeter
EXPOSE 9090
ENTRYPOINT ["guildmeter"]
