# Computer Control

The host wrapper, icon and skill are authored by DeepAgent Studio (Apache-2.0).
Cua Driver 0.69.0 is downloaded on demand from the official trycua/cua release;
no executable is bundled in this plugin. Its core is MIT; see LICENSE-CUA.

Source: https://github.com/trycua/cua/tree/4faf963cb8744a104d920ad1a822a13d02a219d3/libs/cua-driver

The host pins the official Windows x64 ZIP and individual file hashes in
deepagent-app-core/src/computer_control/resource.rs. Spaces, Bench, optional
perception extensions and perception model artifacts are not installed. The
driver's default runtime dependencies remain subject to their upstream notices.
