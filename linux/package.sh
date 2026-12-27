#!/bin/sh
# Builds dist/AxelKeys-linux-amd64.deb (Debian 12+, Ubuntu 22.04+, Mint 21+), .rpm (Fedora), .pkg.tar.gz (Arch)
# and the same files as .tar.gz, which other systems use and every copy updates itself from.
# Run after build-rust.sh on Debian or Ubuntu with the package `rpm`.
set -eu
cd "$(dirname "$0")"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
[ -x axel-linux ] && [ -x axel-ui ] || { echo 'Run build-rust.sh first' >&2; exit 1; }
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
app="$root/deb/opt/axel-keys"
mkdir -p "$app/AxelKeys" "$root/deb/DEBIAN" "$root/deb/usr/share/applications" "$root/deb/etc/apparmor.d" \
    "$root/deb/usr/share/doc/axel-keys" dist
install -m 755 axel-linux axel-ui "$app/"
for f in *.py; do case "$f" in test_*|benchmark.py|quality.py|selftest.py) ;; *) install -m 644 "$f" "$app/";; esac; done
install -m 644 axel.png glass.wgsl symbols.ttf defaults.json \
    fonts-font-awesome.txt fonts-liberation.txt "$app/"
printf '%s\n' "$version" > "$app/VERSION"
install -m 644 ../model/compact.bin "$app/compact.bin"
install -m 644 ../crates/app/assets/keys.bin "$app/AxelKeys/keys.bin"
install -m 644 ../LICENSE ../THIRD-PARTY.txt "$app/"
install -m 644 ../LICENSE "$root/deb/usr/share/doc/axel-keys/copyright"

cat > "$root/deb/usr/share/applications/axel-keys.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Axel Keys
Comment=Corrects typos and the keyboard layout as you type
Comment[ru]=Исправляет опечатки и раскладку, пока вы пишете
Exec=/usr/bin/python3 -I -B /opt/axel-keys/launch.py
Icon=/opt/axel-keys/axel.png
Categories=Utility;Accessibility;
Terminal=false
StartupNotify=true
EOF
# Ubuntu 24.04 forbids user namespaces to programs without a profile. The engine runs in one, with no
# network and no files, so the package gives this right to its own copy of bubblewrap and to nothing else.
cat > "$root/deb/etc/apparmor.d/axel-keys" <<'EOF'
abi <abi/4.0>,
include <tunables/global>

profile axel-keys-bwrap /opt/axel-keys/bwrap flags=(unconfined) {
  userns,
}
EOF
cat > "$root/deb/DEBIAN/control" <<EOF
Package: axel-keys
Version: $version
Architecture: amd64
Maintainer: Axel <axelsadovv@users.noreply.github.com>
Homepage: https://github.com/axelsadovv/Axel-Keys
Section: utils
Priority: optional
Installed-Size: $(du -sk "$app" | cut -f1)
Depends: python3 (>= 3.10), python3-gi, python3-gi-cairo, python3-cairo, python3-xlib, gir1.2-gtk-3.0, gir1.2-ibus-1.0, ibus, ibus-gtk3, bubblewrap, gir1.2-atspi-2.0, at-spi2-core
Recommends: gir1.2-gstreamer-1.0, gstreamer1.0-plugins-base, gstreamer1.0-plugins-good, gstreamer1.0-pulseaudio
Suggests: gir1.2-xapp-1.0
Description: Corrects typos and the keyboard layout as you type
 Axel Keys mends slips, the wrong layout, spaces and commas, Russian first and
 English second. Everything happens on this computer: no text leaves it.
 Typing in other programs needs IBus, under X11 or Wayland.
EOF
cat > "$root/deb/DEBIAN/conffiles" <<'EOF'
/etc/apparmor.d/axel-keys
EOF
cat > "$root/deb/DEBIAN/triggers" <<'EOF'
interest-noawait /usr/bin/bwrap
EOF
cat > "$root/deb/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
# On installation and whenever bubblewrap itself is updated.
if [ "$1" = configure ] || [ "$1" = triggered ]; then
    install -m 755 /usr/bin/bwrap /opt/axel-keys/bwrap
    if [ -d /sys/kernel/security/apparmor ] && command -v apparmor_parser >/dev/null; then
        # An older AppArmor does not know `userns` and does not forbid it either.
        apparmor_parser -r -T -W /etc/apparmor.d/axel-keys 2>/dev/null || true
    fi
fi
EOF
cat > "$root/deb/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = remove ]; then
    rm -f /opt/axel-keys/bwrap
    if [ -d /sys/kernel/security/apparmor ] && command -v apparmor_parser >/dev/null; then
        apparmor_parser -R /etc/apparmor.d/axel-keys 2>/dev/null || true
    fi
fi
EOF
chmod 755 "$root/deb/DEBIAN/postinst" "$root/deb/DEBIAN/prerm"
dpkg-deb --root-owner-group -Zxz --build "$root/deb" dist/AxelKeys-linux-amd64.deb
mkdir "$root/tar" && cp -r "$app" "$root/tar/AxelKeys" && install -m 644 install.py README.md "$root/tar/AxelKeys/"
tar -C "$root/tar" --owner=0 --group=0 -czf dist/AxelKeys-linux-amd64.tar.gz AxelKeys

# Fedora: SELinux instead of AppArmor, user namespaces are allowed.
files="$root/files"; mkdir "$files"; cp -r "$root/deb/opt" "$root/deb/usr" "$files/"; rm -r "$files/usr/share/doc"
cat > "$root/axel-keys.spec" <<EOF
Name: axel-keys
Version: $version
Release: 1
Summary: Corrects typos and the keyboard layout as you type
License: Custom, see /opt/axel-keys/LICENSE
URL: https://github.com/axelsadovv/Axel-Keys
AutoReqProv: no
Requires: python3 >= 3.10, python3-gobject, python3-cairo, python3-xlib, gtk3, ibus, ibus-gtk3, bubblewrap, at-spi2-core
%description
Axel Keys mends slips, the wrong layout, spaces and commas, Russian first and
English second. Everything happens on this computer: no text leaves it.
%install
cp -r $files/. %{buildroot}/
%files
/opt/axel-keys
/usr/share/applications/axel-keys.desktop
EOF
rpmbuild -bb --quiet --target x86_64 --define "_topdir $root/rpm" --define '__strip /bin/true' \
    --define '__brp_mangle_shebangs %{nil}' --define '_binary_payload w3.xzdio' "$root/axel-keys.spec"
cp "$root"/rpm/RPMS/x86_64/*.rpm dist/AxelKeys-linux-x86_64.rpm

cat > "$files/.PKGINFO" <<EOF
pkgname = axel-keys
pkgbase = axel-keys
pkgver = $version-1
pkgdesc = Corrects typos and the keyboard layout as you type
url = https://github.com/axelsadovv/Axel-Keys
builddate = $(date +%s)
packager = Axel
size = $(du -sb "$app" | cut -f1)
arch = x86_64
license = custom
depend = python-gobject
depend = python-cairo
depend = python-xlib
depend = gtk3
depend = ibus
depend = bubblewrap
depend = at-spi2-core
optdepend = gst-python: sounds
EOF
tar -C "$files" --owner=0 --group=0 -czf dist/AxelKeys-linux-arch.pkg.tar.gz .PKGINFO opt usr
ls -l dist
