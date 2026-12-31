#!/bin/zsh
# Plays scripts with the packed game for Linux, in an Ubuntu without a screen or a graphics card. Slow, but it shows that the game starts, draws and plays:
#
#   tools/linux/try.sh tests/linux.txt
#
# Pictures go to target/linux-play.
set -e
cd ${0:A:h}/../..
docker build -q --platform linux/amd64 -t trackgame-linux-try -f tools/linux/Try.Dockerfile tools/linux > /dev/null
rm -rf target/linux-play; mkdir -p target/linux-play/target/play
for s in $@; do
  echo $s
  docker run --rm --platform linux/amd64 --cpus ${CPUS:-8} --user $(id -u):$(id -g) -e HOME=/tmp -e XDG_RUNTIME_DIR=/tmp \
    -v $PWD/target/pack/plain-linux:/pack:ro -v $PWD/tests:/work/tests:ro -v $PWD/target/linux-play/target:/work/target -w /work trackgame-linux-try \
    sh -c "tar -xzf /pack/TrackGame-linux.tar.gz -C /tmp && xvfb-run -a -s '-screen 0 1280x800x24' /tmp/TrackGame/trackgame --play $s"
done
