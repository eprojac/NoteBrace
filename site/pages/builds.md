---
title: Builds
description: Run the build that fits the file or its project, with the errors beside the lines they belong to.
---
{{Build > Build}} runs the build that fits the file or its project: Cargo, Make, npm, Go, Python and others, twenty
tools in all. {{Build > Choose and Build}} offers the choices, such as the tests of Cargo.

![A Python file that failed: its output below, and the message beside the line it belongs to.](shot:build-errors)

- {{Find > Next Place Found}} steps through the errors.
- {{Build > Stop Build}} ends a build that runs.
- {{View > Output Panel}} shows and hides what it printed.
- {{Build > New Build File}} starts a build of your own.
- The menu Build › Build for This Window chooses the build that Build runs in this window, such as Make instead of the
  one that fits; Whichever Fits goes back.
- Escape hides the messages of the last build once there is nothing else for it to close.

With [Hide secrets](secrets.html) on, what the `.env` files of the project call a password, a key or a token shows as
stars in the output too.

## Your own builds

A build file names the build and what it runs, `"run": ["make", "test"]` or a `"shell"` line, and says when it fits
with `"languages"` and `"files"` such as `["Makefile"]`; `"tasks"` adds its other commands. `$file`, `$file_folder`,
`$folder` and `$project_folder` stand for the file, its folder, the open folder and the project's folder, and
`problem_pattern` finds the file, line, column and message in the output.

## Settings

- {{setting:build_saves_first}}: this file, all files, or nothing.
- {{setting:build_opens_panel}}: show the output when a build starts.
- {{setting:errors_beside_lines}}: the messages of a build stand where the mistake is.
