# An image that holds only the executable of `bin/site.pas`, with the site inside it
# (docs/guide/embedded-site.md). The Linux executables of `puy build` are linked statically with
# musl, so they need no files of a base image. Build the executable first, then the image:
#
#   puy build --target linux-x64
#   docker build -t embedded-site .
#   docker run --rm -p 8080:8080 embedded-site
#
# For an Arm image, build with `--target linux-arm64` and pass `--build-arg TARGET=linux-arm64`
# (and `--platform linux/arm64`) to `docker build`.
FROM scratch
ARG TARGET=linux-x64
COPY dist/${TARGET}/site /site
# Any user: the program writes no files, and 8080 needs no privilege
USER 65534:65534
EXPOSE 8080
ENTRYPOINT ["/site"]
