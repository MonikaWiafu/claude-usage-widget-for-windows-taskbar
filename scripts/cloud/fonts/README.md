Selawik is Microsoft's open-source, metric-compatible stand-in for Segoe UI
(SIL Open Font License 1.1, see OFL.txt). Wine has no Segoe UI, so
`scripts/cloud.sh` installs these and maps Segoe UI / Segoe UI Semibold to them,
which keeps cloud screenshots close to how the widget looks on Windows.

Built with fontmake from the UFO sources at https://github.com/microsoft/Selawik
(commit 89362e8): Regular is the Regular master, Semibold is interpolated at
weight 600 between the Regular and Bold masters.
