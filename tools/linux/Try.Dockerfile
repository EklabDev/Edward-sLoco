# Starts the packed game for Linux without a screen or a graphics card: `tools/linux/try.sh`.
FROM ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends xvfb xauth mesa-vulkan-drivers libvulkan1 libasound2 libudev1 \
    libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 && rm -rf /var/lib/apt/lists/*
