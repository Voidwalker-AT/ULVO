@echo off
rem ULVO VS Code Full Mode
rem Launches VS Code with standard extension configuration enabled.
rem Preserves all existing extensions, settings, user profiles, and project files.

python "%~dp0..\scripts\vscode_launcher.py" --mode full %*
