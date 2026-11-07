@echo off
rem ULVO VS Code Persistent Full Development Mode Restorer
rem Restores VS Code to standard full-development configuration with all extensions.
rem Does NOT launch VS Code.
rem Preserves all existing extensions, settings, user profiles, and project files.

python "%~dp0..\scripts\vscode_mode_manager.py" full %*
