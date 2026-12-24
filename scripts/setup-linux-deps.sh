#!/usr/bin/env bash
set -euo pipefail

sudo apt-get update
sudo apt-get install -y \
  build-essential \
  pkg-config \
  libfontconfig-dev \
  libwayland-dev \
  libxkbcommon-dev \
  libxcb1-dev \
  libxkbcommon-x11-dev \
  libvulkan1 \
  mesa-vulkan-drivers \
  vulkan-tools \
  fonts-noto-cjk \
  xvfb \
  imagemagick

echo "Verifying Vulkan ICD availability..."
vulkaninfo --summary || echo "Warning: vulkaninfo reported no device; wgpu GL/software fallback may be needed."
