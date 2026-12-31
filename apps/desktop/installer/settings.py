"""Layout of the disk image, read by dmgbuild. Paths come from scripts/release.sh."""
import os.path

app = defines["app"]  # noqa: F821
files = [app]
symlinks = {"Applications": "/Applications"}
icon = defines["icon"]  # noqa: F821
background = defines["background"]  # noqa: F821
format = "ULFO"
window_rect = ((240, 180), (660, 468))  # the title bar takes 28 of the height
default_view = "icon-view"
show_toolbar = show_status_bar = show_tab_view = show_pathbar = show_sidebar = False
icon_size = 112
text_size = 13
icon_locations = {os.path.basename(app): (172, 246), "Applications": (488, 151)}
# no hide_extensions: it writes Finder data onto the app, which breaks its signature
