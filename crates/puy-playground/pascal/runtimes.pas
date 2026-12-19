// Makes the runtimes of the Playground's site (docs/spec/playground.md 9.1) from the archives of
// the runtimes of a release (docs/spec/build.md 8.5), unpacked into one folder: it writes the
// folder that js/assemble.mjs copies to `runtime/` of the site.
//
// - `web/`: the runtime of the browser compressed with Zstandard as `puy build --compress` writes
//   it (`puy-runtime.wasm`), and the unpacker `puy-stub.wasm`, the glue `puy.js`, the templates
//   `index.html` and `standalone.html` and THIRD-PARTY-NOTICES of the archive as they are;
// - `<target>/` for each target given: the runtime and `puy-stub` compressed with Zstandard
//   (`puy-runtime.zst`, `puy-stub.zst`) and THIRD-PARTY-NOTICES of the archive;
// - `runtimes.json`: the version, the fingerprint of the set of extensions, and for each target
//   the lengths and SHA-256 of the files compressed and unpacked (docs/spec/playground.md 9.1).
//
// Every archive must describe (`describe.json`) a runtime of `<version>` built for release, with
// the set of extensions of the runtime of `web`. The release workflow checks the archives against
// SHA256SUMS before it unpacks them.
//
// Usage: puy run crates/puy-playground/pascal/runtimes.pas -- <version> <archives> <out> [<target>...]
//
// `<archives>` holds the folders `puy-runtime-<version>-web/` and `puy-runtime-<version>-<target>/`
// of the archives; `<out>` must not exist.
program Runtimes;

uses
  Puy.Zstd,
  System.Hash,
  System.IOUtils,
  System.JSON,
  System.SysUtils;

const
  // The targets of the releases besides `web` (docs/spec/build.md 8.1)
  Targets: array[0..5] of string = (
    'linux-x64',
    'linux-arm64',
    'macos-x64',
    'macos-arm64',
    'windows-x64',
    'windows-arm64'
  );
  // The files of the archive of `web` put in `web/` as they are
  WebFiles: array[0..4] of string = (
    'puy-stub.wasm',
    'puy.js',
    'index.html',
    'standalone.html',
    'THIRD-PARTY-NOTICES'
  );

var
  Version, Archives, OutDir: string;
  // The fingerprint of the set of extensions, of the archive of `web`
  Fingerprint: string;

// The lowercase hexadecimal SHA-256 of `Bytes`.
function Sha256(const Bytes: TBytes): string;
begin
  var Hash := THashSHA2.Create;
  Hash.Update(Bytes);
  Result := Hash.HashAsString;
end;

// The folder of the archive of `Target`, with a delimiter at its end.
function ArchiveOf(const Target: string): string;
begin
  Result := IncludeTrailingPathDelimiter(
    TPath.Combine(Archives, 'puy-runtime-' + Version + '-' + Target)
  );
  if not TDirectory.Exists(Result) then
    raise Exception.Create('no folder of the archive of ' + Target + ': ' + Result);
end;

// The fingerprint of the set of extensions that the archive `Folder` of `Target` describes; it
// must describe a runtime of `Version` built for release.
function FingerprintOf(const Folder, Target: string): string;
begin
  var Description := TJSONObject.ParseJSONValue(TFile.ReadAllText(Folder + 'describe.json'));
  // Not JSON: say which archive, rather than failing on nil
  if Description = nil then
    raise Exception.Create(Target + ': describe.json is not JSON');
  var Described := Description.GetValue<string>('version');
  if Described <> Version then
    raise Exception.Create(
      Target + ': describe.json is of the version ' + Described + ', not ' + Version
    );
  if Description.GetValue<string>('profile') <> 'release' then
    raise Exception.Create(Target + ': describe.json does not describe a runtime built for release');
  Result := Description.GetValue<string>('fingerprint');
end;

// `Bytes` compressed with Zstandard, checked to unpack to them again.
function Pack(const Bytes: TBytes; const What: string): TBytes;
var
  Unpacked: TBytes;
begin
  ZstdCompress(Bytes, Result);
  ZstdDecompress(Result, Unpacked, Length(Bytes));
  if (Length(Unpacked) <> Length(Bytes)) or (Sha256(Unpacked) <> Sha256(Bytes)) then
    raise Exception.Create(What + ' does not unpack to itself');
end;

// Writes `Bytes` compressed to `<out>/<Path>` and returns what runtimes.json says of them.
function WritePacked(const Bytes: TBytes; const Path: string): TJSONObject;
begin
  var Compressed := Pack(Bytes, Path);
  TFile.WriteAllBytes(TPath.Combine(OutDir, Path), Compressed);
  Result := TJSONObject.Create;
  Result.AddPair('path', Path);
  Result.AddPair('length', Int64(Length(Compressed)));
  Result.AddPair('sha256', Sha256(Compressed));
  Result.AddPair('unpackedLength', Int64(Length(Bytes)));
  Result.AddPair('unpackedSha256', Sha256(Bytes));
end;

// Writes `web/`.
procedure WriteWeb;
begin
  var Folder := ArchiveOf('web');
  Fingerprint := FingerprintOf(Folder, 'web');
  var Web := TPath.Combine(OutDir, 'web');
  TDirectory.CreateDirectory(Web);
  TFile.WriteAllBytes(
    TPath.Combine(Web, 'puy-runtime.wasm'),
    Pack(TFile.ReadAllBytes(Folder + 'puy-runtime.wasm'), 'web/puy-runtime.wasm')
  );
  for var Name in WebFiles do
    TFile.Copy(Folder + Name, TPath.Combine(Web, Name));
end;

// Writes `<Target>/` and returns what runtimes.json says of it.
function WriteTarget(const Target: string): TJSONObject;
begin
  var Folder := ArchiveOf(Target);
  if FingerprintOf(Folder, Target) <> Fingerprint then
    raise Exception.Create(Target + ': the set of extensions is not the one of web');
  var Exe := '';
  if Target.StartsWith('windows-') then
    Exe := '.exe';
  TDirectory.CreateDirectory(TPath.Combine(OutDir, Target));
  Result := TJSONObject.Create;
  Result.AddPair(
    'runtime',
    WritePacked(TFile.ReadAllBytes(Folder + 'puy-runtime' + Exe), Target + '/puy-runtime.zst')
  );
  Result.AddPair(
    'stub',
    WritePacked(TFile.ReadAllBytes(Folder + 'puy-stub' + Exe), Target + '/puy-stub.zst')
  );
  TFile.Copy(
    Folder + 'THIRD-PARTY-NOTICES',
    TPath.Combine(TPath.Combine(OutDir, Target), 'THIRD-PARTY-NOTICES')
  );
end;

// Whether `Target` is one of `Targets`.
function IsTarget(const Target: string): Boolean;
begin
  for var Known in Targets do
    if Known = Target then
      Exit(True);
  Result := False;
end;

begin
  if ParamCount < 3 then
  begin
    WriteLn(ErrOutput, 'usage: runtimes.pas <version> <archives> <out> [<target>...]');
    Halt(2);
  end;
  Version := ParamStr(1);
  Archives := ParamStr(2);
  OutDir := ParamStr(3);
  // The arguments are checked before anything is written
  for var I := 4 to ParamCount do
  begin
    if not IsTarget(ParamStr(I)) then
      raise Exception.Create('not a target of the releases: ' + ParamStr(I));
    for var J := 4 to I - 1 do
      if ParamStr(J) = ParamStr(I) then
        raise Exception.Create('the target ' + ParamStr(I) + ' is given twice');
  end;
  if TDirectory.Exists(OutDir) or TFile.Exists(OutDir) then
    raise Exception.Create(OutDir + ' exists');
  TDirectory.CreateDirectory(OutDir);

  WriteWeb;
  var Manifest := TJSONObject.Create;
  Manifest.AddPair('format', Int64(1));
  Manifest.AddPair('version', Version);
  Manifest.AddPair('fingerprint', Fingerprint);
  var Written := TJSONObject.Create;
  Manifest.AddPair('targets', Written);
  for var I := 4 to ParamCount do
    Written.AddPair(ParamStr(I), WriteTarget(ParamStr(I)));
  TFile.WriteAllText(TPath.Combine(OutDir, 'runtimes.json'), Manifest.Format(2) + #10);
  WriteLn('runtimes.pas: wrote ', OutDir, ' (web and ', ParamCount - 3, ' targets)');
end.
