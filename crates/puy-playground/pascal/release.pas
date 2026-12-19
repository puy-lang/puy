// Makes the Playground's zip of a release (docs/spec/playground.md 9.1): fills the template of
// the page that opens from file:// (written by js/standalone.mjs) with the modules in Base64, and
// writes `puy-playground-<version>.zip` into the folder of the site, with the files of the folder
// and the page under one folder `puy-playground-<version>/`. The release workflow runs it with
// the `puy` it builds; the version is the glue's (`VERSION` of puy.js).
//
// The Playground's module is put compressed with Zstandard, as `puy build --compress` writes it,
// with the runtime of `runtime/web/` (compressed already by pascal/runtimes.pas), and the page
// unpacks them with the unpacker it holds (`runtime/web/puy-stub.wasm`; docs/spec/web.md 4.7).
// The zip has the runtime of the browser alone: not the native runtimes of `runtime/` nor their
// manifest, which the page of file:// does not use (docs/design/wasm.md 5.11.4).
//
// Usage: puy run crates/puy-playground/pascal/release.pas -- <folder> <template>
program Release;

uses
  Puy.Zstd,
  System.Generics.Collections,
  System.IOUtils,
  System.NetEncoding,
  System.SysUtils,
  System.Zip;

const
  VersionMark = 'export const VERSION = "';
  ReadMe =
      'The Playground of Puy, to use without the site.' + #10 +
      #10 +
      '- Open playground.html (double-click it): the Playground in one page, which works from a' +
      #10 +
      '  folder of the computer without a network. It unpacks its modules when it opens.' + #10 +
      '- Or serve this folder with any static file server (for example' + #10 +
      '  `python3 -m http.server` here) and open index.html from it.' + #10 +
      #10 +
      'LICENSE, NOTICE and THIRD-PARTY-NOTICES say under which licenses it is.' + #10;

// The version of the glue `Glue` (the text of puy.js).
function VersionOf(const Glue: string): string;
begin
  var At := Glue.IndexOf(VersionMark);
  if At < 0 then
    raise Exception.Create('puy.js has no VERSION');
  At := At + Length(VersionMark);
  var Close := Glue.IndexOf('"', At);
  if Close < 0 then
    raise Exception.Create('puy.js has no VERSION');
  Result := Glue.Substring(At, Close - At);
end;

// The Base64 of `Bytes`, on one line.
function Base64(const Bytes: TBytes): string;
begin
  var Encoding := TBase64Encoding.Create(0);
  try
    Result := Encoding.EncodeBytesToString(Bytes);
  finally
    Encoding.Free;
  end;
end;

// The Base64 of the module `Path` compressed with Zstandard.
function CompressedBase64(const Path: string): string;
var
  Compressed: TBytes;
begin
  ZstdCompress(TFile.ReadAllBytes(Path), Compressed);
  Result := Base64(Compressed);
end;

// Puts `Value` in place of `Mark`, which the page must have once.
procedure Fill(var Page: string; const Mark, Value: string);
begin
  var At := Page.IndexOf(Mark);
  if (At < 0) or (Page.IndexOf(Mark, At + 1) >= 0) then
    raise Exception.Create('the template does not have ' + Mark + ' once');
  Page := Page.Substring(0, At) + Value + Page.Substring(At + Length(Mark));
end;

// The name of the file `Path` under `Root` (which ends with a delimiter), with `/`.
function RelativeName(const Path, Root: string): string;
begin
  Result := StringReplace(
    Path.Substring(Length(Root)),
    PathDelim,
    '/',
    [TReplaceFlag.rfReplaceAll]
  );
end;

begin
  if ParamCount <> 2 then
  begin
    WriteLn(ErrOutput, 'usage: release.pas <folder> <template>');
    Halt(2);
  end;
  var Folder := IncludeTrailingPathDelimiter(ExpandFileName(ParamStr(1)));
  var Version := VersionOf(TFile.ReadAllText(Folder + 'puy.js'));
  var Top := 'puy-playground-' + Version;

  // The page: the marks of js/standalone.mjs filled (the marks are not in the values, which are
  // Base64)
  var Page := TFile.ReadAllText(ParamStr(2));
  Fill(Page, '{{puy-playground-wasm}}', CompressedBase64(Folder + 'puy_playground.wasm'));
  var Web := Folder + 'runtime' + PathDelim + 'web' + PathDelim;
  Fill(Page, '{{puy-runtime-wasm}}', Base64(TFile.ReadAllBytes(Web + 'puy-runtime.wasm')));
  Fill(Page, '{{puy-unpacker}}', Base64(TFile.ReadAllBytes(Web + 'puy-stub.wasm')));

  // The files of the folder in the order of their names, without the zips of the Playground (of
  // this version, made again, or of another left there) and of `runtime/` only those of `web/`
  var Names := TList<string>.Create;
  try
    for var Path in TDirectory.GetFiles(Folder, '*', TSearchOption.soAllDirectories) do
    begin
      var Name := RelativeName(Path, Folder);
      if Name.StartsWith('puy-playground-') and Name.EndsWith('.zip') then
        Continue;
      if Name.StartsWith('runtime/') and not Name.StartsWith('runtime/web/') then
        Continue;
      Names.Add(Name);
    end;
    Names.Sort;
    var ZipName := Folder + Top + '.zip';
    var Zip := TZipFile.Create;
    try
      Zip.Open(ZipName, TZipMode.zmWrite);
      Zip.Add(TEncoding.UTF8.GetBytes(ReadMe), Top + '/README.txt');
      Zip.Add(TEncoding.UTF8.GetBytes(Page), Top + '/playground.html');
      for var Name in Names do
        Zip.Add(
          Folder + StringReplace(Name, '/', PathDelim, [TReplaceFlag.rfReplaceAll]),
          Top + '/' + Name
        );
      Zip.Close;
    finally
      Zip.Free;
    end;
    WriteLn(
      'release.pas: wrote ',
      ZipName,
      ' (',
      Names.Count + 2,
      ' files; playground.html of ',
      Length(Page),
      ' characters)'
    );
  finally
    Names.Free;
  end;
end.
