@echo off
rem ULVO VS Code Persistent Lightweight Mode Selector
rem Persistently configures VS Code to open in lightweight mode without extensions.
rem Does NOT launch VS Code.
rem Preserves all existing extensions, settings, user profiles, and project files.

python "%~dp0..\scripts\vscode_mode_manager.py" lite %*
