@echo off
rem ULVO VS Code Lightweight Mode
rem Launches VS Code with extensions disabled in an isolated new window.
rem Preserves all existing extensions, settings, user profiles, and project files.

python "%~dp0..\scripts\vscode_launcher.py" --mode lite %*
