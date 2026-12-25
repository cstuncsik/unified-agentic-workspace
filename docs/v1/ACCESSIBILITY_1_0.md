# Installed Linux screen reader check

[Release evidence](VERIFICATION_1_0.md) · [Installed desktop journeys](INSTALLED_1_0.md) · [Keyboard and speech probe](../../scripts/a11y/installed.py)

## Observations

The check ran the dpkg-installed UAW 1.0.0-rc.1 on Debian 12 arm64 with WebKitGTK 2.50.6, AT-SPI 2.46.0, Orca 43.1, Speech Dispatcher 0.11.4 and Xvfb at 1280 × 1024. The app and Orca ran as an unprivileged user with a new home, a separate D-Bus session and only loopback connectivity. Real Orca generated the speech text. A dummy speech module and ALSA null device suppressed audio. This tests Orca's output decisions and the native accessibility tree. It does not establish audible pronunciation, braille, other screen readers or full accessibility conformance.

| Check | Result |
| --- | --- |
| New chat | **Passed.** Ctrl+N focused Message. Tab reached Attach files. Orca spoke both. Shift+Tab returned to the editor. Connect a provider was available before account setup. |
| Settings | **Passed.** Ctrl+, opened a named Settings dialog with focus on Close settings. Six Tab presses reached Updates. Space selected it. AT-SPI exposed the pressed state, Software updates landmark, version and Find your data heading. Escape restored Message focus. |
| Disabled update feed | **Failed initially**, then **passed** after adding a focusable named region. Tab from Updates placed focus on the disabled-feed explanation. Orca spoke the heading and the description including the verified-installer instruction. **Unverified** on an update-enabled build. |
| Failure recovery | **Passed on focus.** Using keys only, added a keyless Ollama preset at localhost with a synthetic model. With no listening server the message failed. AT-SPI exposed Reply failed, a provider error and a Retry response button. Shift+Tab twice reached Retry. After associating the error with that control, Orca spoke the provider failure and endpoint guidance. The probe never activates Retry. |
| Automatic failure speech | **Failed.** Orca did not announce the provider failure while focus stayed on Message during a six-second wait, including after the persistent live region was added. The error could be read on Retry focus. Keep this open for WebKitGTK and Orca investigation. Orca also logged an AT-SPI cache warning while the modal closed. The focus checks still passed. |

The initial private package had SHA-256 `abfdb28bf26acb556156cefe3194baf6f37eb7c432146ad4deb40475f9620419`. The follow-up Debian package had SHA-256 `9f221df9cfeee5771f00ca2757c40c2225e97751e6f323520223330a7785d8ee`. Its installed executable had SHA-256 `7603793eed5d295861c2d186bd4c12d4dc874afd331cca543c6506db7ca1ba68`. No public binaries, real chat history or OS credentials were used. A first log check read buffered output too soon. The probe now stops Orca before parsing its speech output. The final run passed all nine on-focus speech checks and reported the missing automatic announcement separately. UAW, Orca and Xvfb had exited before the disposable container and dependency cache were removed.

## Repeat on a disposable Debian builder

Use a private local `.deb` with inactive update checks. Start with a matching Debian-family UAW test image containing WebKitGTK, Python 3, D-Bus, Xvfb and xauth. The run here used a cached `uaw-e2e` image. The two steps below separate prerequisite downloads from the installed session. Set `package` to the absolute path of the private package and run from the repository root.

```sh
deps=$(mktemp -d)
docker run --rm --mount "type=bind,src=$deps,dst=/packages" \
  --entrypoint bash uaw-e2e -ec '
    apt-get update
    apt-get --download-only --no-install-recommends -y \
      -o Dir::Cache::archives=/packages/ install \
      at-spi2-core python3-pyatspi orca speech-dispatcher xdotool dbus-x11
  '
docker run --rm --init --network none \
  --mount "type=bind,src=$deps,dst=/packages,readonly" \
  --mount "type=bind,src=$package,dst=/uaw.deb,readonly" \
  --mount "type=bind,src=$PWD/scripts/a11y,dst=/probe,readonly" \
  --entrypoint bash uaw-e2e -ec '
    DEBIAN_FRONTEND=noninteractive dpkg -i /packages/*.deb /uaw.deb
    sha256sum /uaw.deb /usr/bin/uaw
    bash /probe/installed.sh
  '
```

The [launcher](../../scripts/a11y/installed.sh) creates the isolated session, bounds its lifetime and stops the GUI and reader. Docker removes the profile, display, bus and private logs with the container. Remove only the temporary package cache created above after the run. Never run the probe in a daily desktop session. Screen reader logs can contain entered text. The automatic speech result is reported separately from the on-focus assertions. Inspect both even if the script succeeds.
