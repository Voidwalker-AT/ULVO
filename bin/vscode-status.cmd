@echo off
rem ULVO VS Code Mode Status Inspector
rem Displays effective mode, active extensions directory, extension count, and ordinary launch behavior.

python "%~dp0..\scripts\vscode_mode_manager.py" status %*
