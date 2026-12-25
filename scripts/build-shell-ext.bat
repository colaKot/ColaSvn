@echo off
setlocal
set "ROOT=%~dp0.."
set "CSC=%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if not exist "%CSC%" (
  echo csc.exe not found: %CSC%
  exit /b 1
)
"%CSC%" /nologo /target:library /optimize+ /platform:anycpu /out:"%ROOT%\bin\ColaSvnShellExt.dll" "%ROOT%\shell-ext\ColaSvnShellExt.cs"
if errorlevel 1 exit /b 1
echo Built %ROOT%\bin\ColaSvnShellExt.dll