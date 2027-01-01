# A Plasma session with logind, rendered to a virtual monitor.
ARG BASE=docker.io/library/ubuntu:24.04
FROM ${BASE}
ENV DEBIAN_FRONTEND=noninteractive
# The Wayland session has one package name before Plasma 6 and another since.
RUN apt-get update && apt-get install -y --no-install-recommends \
      systemd systemd-sysv libpam-systemd dbus dbus-user-session polkitd accountsservice \
      plasma-workspace kwin-wayland python3-gi libglib2.0-bin libcap2-bin \
      libgl1-mesa-dri libegl-mesa0 \
 && (apt-get install -y --no-install-recommends plasma-workspace-wayland \
     || apt-get install -y --no-install-recommends plasma-session-wayland) \
 && rm -rf /var/lib/apt/lists/*
# This account exists only in the image.
RUN (userdel -r ubuntu || true) && useradd -m -u 1000 -s /bin/bash tester \
 && echo tester:tester | chpasswd \
 && mkdir -p /etc/systemd/user/plasma-kwin_wayland.service.d
# An unprivileged container cannot grant the capability this binary asks for.
RUN setcap -r /usr/bin/kwin_wayland
COPY bluez.conf /etc/dbus-1/system.d/perto-bluez.conf
COPY kde.service /etc/systemd/system/session.service
COPY radio.service /etc/systemd/system/
COPY kde.conf /etc/systemd/user/plasma-kwin_wayland.service.d/perto.conf
RUN systemctl enable session.service radio.service \
 && systemctl mask getty.target console-getty.service systemd-udevd.service
CMD ["/sbin/init"]
