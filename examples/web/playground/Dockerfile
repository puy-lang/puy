# An image that holds only the executable of `bin/playground.pas`, with the Playground inside it
# (docs/guide/embedded-site.md 7). Copy the Playground's site to `site/` and build the executable
# first, then the image:
#
#   puy build --target linux-x64
#   docker build -t puy-playground .
#   docker run --rm -p 8080:8080 puy-playground
#
# For an Arm image, build with `--target linux-arm64` and pass `--build-arg TARGET=linux-arm64`
# (and `--platform linux/arm64`) to `docker build`.
FROM scratch
ARG TARGET=linux-x64
COPY dist/${TARGET}/playground /playground
# Any user: the program writes no files, and 8080 needs no privilege
USER 65534:65534
EXPOSE 8080
ENTRYPOINT ["/playground"]
