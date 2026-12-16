@echo off
setlocal
set "ORCA_HOME=%~dp0"
if exist "%~dp0local-a1\head.bin" set "ORCARUST_A1_HEAD=%~dp0local-a1\head.bin"
powershell.exe -NoLogo -NoProfile -NonInteractive -Command ^
  "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue';" ^
  "if (-not [Environment]::Is64BitOperatingSystem) {throw 'Serve Windows x64.'};" ^
  "$root = $env:ORCA_HOME; $name = 'OrcaRust-windows-x64.zip';" ^
  "$hashes = Get-Content -LiteralPath (Join-Path $root 'SHA256SUMS');" ^
  "$line = @($hashes | Where-Object { $_.EndsWith('  ' + $name) });" ^
  "if ($line.Count -ne 1 -or $line[0] -notmatch '^[a-f0-9]{64}  ') {throw 'SHA256SUMS non valido.'};" ^
  "$expected = $line[0].Substring(0,64); $cache = Join-Path $root '.portable';" ^
  "$dir = Join-Path $cache ('win-' + $expected.Substring(0,16));" ^
  "$exe = Join-Path $dir 'OrcaRust/OrcaRust.exe';" ^
  "if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {" ^
  "  $work = Join-Path $cache ([guid]::NewGuid().ToString('N'));" ^
  "  [void][IO.Directory]::CreateDirectory($work);" ^
  "  try {" ^
  "    $zip = Join-Path $work $name; $local = Join-Path $root $name;" ^
  "    if (Test-Path -LiteralPath $local) {Copy-Item -LiteralPath $local -Destination $zip} else {" ^
  "      Write-Host 'Scarico OrcaRust per Windows da GitHub...';" ^
  "      [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
  "      Invoke-WebRequest -UseBasicParsing -Uri ('https://github.com/demforce/OrcaSlicer-in-Rust/releases/download/v0.3.0/' + $name) -OutFile $zip;" ^
  "    };" ^
  "    if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) {throw 'Verifica SHA-256 fallita.'};" ^
  "    $temp = Join-Path $work 'app'; Expand-Archive -LiteralPath $zip -DestinationPath $temp;" ^
  "    [IO.Directory]::Move($temp,$dir);" ^
  "  } finally {Remove-Item -LiteralPath $work -Recurse -Force}" ^
  "}; Start-Process -FilePath $exe -WorkingDirectory $root"
if errorlevel 1 (
  echo Avvio non riuscito. Puoi estrarre lo ZIP Windows e aprire OrcaRust.exe.
  pause
  exit /b 1
)
