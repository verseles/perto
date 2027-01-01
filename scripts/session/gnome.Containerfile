# A complete GNOME login with logind and GDM, rendered to a virtual monitor.
ARG BASE=docker.io/library/ubuntu:24.04
FROM ${BASE}
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      systemd systemd-sysv libpam-systemd dbus dbus-user-session polkitd accountsservice \
      gdm3 gnome-shell gnome-session gnome-settings-daemon gjs python3-gi libglib2.0-bin \
      libgl1-mesa-dri libegl-mesa0 libxkbcommon-x11-0 \
 && rm -rf /var/lib/apt/lists/*
# This account exists only in the image. Without a password GNOME never reports a lock.
RUN (userdel -r ubuntu || true) && useradd -m -u 1000 -s /bin/bash tester \
 && echo tester:tester | chpasswd \
 && mkdir -p /etc/systemd/user/org.gnome.Shell@.service.d
COPY bluez.conf /etc/dbus-1/system.d/perto-bluez.conf
COPY gnome.service /etc/systemd/system/session.service
COPY radio.service /etc/systemd/system/
COPY gnome.conf /etc/systemd/user/org.gnome.Shell@.service.d/perto.conf
COPY gnome.conf /etc/systemd/user/org.gnome.Shell@wayland.service.d/perto.conf
RUN systemctl enable session.service radio.service \
 && systemctl mask getty.target console-getty.service systemd-udevd.service
CMD ["/sbin/init"]
