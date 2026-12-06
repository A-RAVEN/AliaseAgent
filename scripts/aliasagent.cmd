@echo off
setlocal
set "aliasagent_repo=%~dp0.."
dart --packages="%aliasagent_repo%\.dart_tool\package_config.json" "%aliasagent_repo%\bin\alias_agent.dart" %*
exit /b %errorlevel%
