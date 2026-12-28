// puy-test: no-fs, clock=1781000000000000000
program ArchiveExtractLinks;

// Extracting where links lead out of the directory (docs/spec/stdlib/System.Zip/README.md 7 and
// Puy.Tar/README.md 5.1): links there before, and those that take the place of a directory while
// the archive is extracted. Nothing outside may change.
// crates/puy-testsuite/tests/directory_scope.rs runs this program in a directory of the OS, given
// as its argument, and expects the same output.

uses
  Puy.Tar,
  Puy.Testing,
  System.Classes,
  System.IOUtils,
  System.SysUtils,
  System.Zip;

type
  // Calls OnRead once, when it is read from After on.
  THookedStream = class(TBytesStream)
  public
    After: Int64;
    OnRead: TProc;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function THookedStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Assigned(OnRead) and (Position >= After) then
  begin
    var Hook: TProc := OnRead;
    OnRead := nil;
    Hook();
  end;
  Result := inherited Read(Buffer, Offset, Count);
end;

var
  // With a `/` at its end
  Root: string;

procedure Show(const Title: string; E: Exception);
begin
  Write(Title, ': ', E.ClassName, ': ', E.Message);
  if E is EZipException then
    Write(' (', EZipException(E).ErrorKind, ')')
  else if E is ETarError then
    Write(' (', ETarError(E).ErrorKind, ')');
  WriteLn;
end;

// A new `out` and what is outside of it.
procedure Prepare;
begin
  for var Name in ['out', 'outside'] do
    if TDirectory.Exists(Root + Name) then
      TDirectory.Delete(Root + Name, True);
  TDirectory.CreateDirectory(Root + 'outside');
  TFile.WriteAllText(Root + 'outside/kept', 'safe');
  TFile.SetLastWriteInstant(Root + 'outside', TInstant.FromUnixSeconds(1000));
  TDirectory.CreateDirectory(Root + 'out/real');
end;

procedure CheckOutside;
begin
  Write('  outside:');
  for var Name in TDirectory.GetFileSystemEntries(Root + 'outside') do
    Write(' ', TPath.GetFileName(Name), '=', TFile.ReadAllText(Name));
  WriteLn(' ', TFile.GetInfo(Root + 'outside').Modified = 1000000000000);
end;

// Puts a link that leads out in the place of the directory out/d.
procedure Exchange;
begin
  TDirectory.Delete(Root + 'out/d', True);
  TFile.CreateSymLink(Root + 'out/d', '../outside');
end;

function ZipOf(const Names: array of string): THookedStream;
begin
  Result := THookedStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(Result, TZipMode.zmWrite);
  for var Name in Names do
    Zip.Add(TEncoding.UTF8.GetBytes('new'), Name, TZipCompression.zcStored);
  Zip.Free;
end;

procedure Unzip(const Name: string; CreateSubdirs: Boolean = True);
begin
  var Zip := TZipFile.Create;
  Zip.Open(ZipOf([Name]), TZipMode.zmRead);
  try
    Zip.Extract(0, Root + 'out', CreateSubdirs);
    WriteLn(Name, ': ok');
  except
    on E: Exception do
      Show(Name, E);
  end;
  Zip.Free;
end;

function TarOf(const Names: array of string): TStream;
begin
  Result := TBytesStream.Create;
  var W := TTarWriter.Create(Result);
  for var Name in Names do
  begin
    var E := Default(TTarEntry);
    E.Name := Name;
    E.Modified := TInstant.FromUnixSeconds(5);
    E.Permissions := [TFilePermission.fpOwnerRead, TFilePermission.fpOwnerWrite];
    if Name.EndsWith('>') then
    begin
      // To a file outside, once out/d is a link
      E.Kind := TTarEntryKind.HardLink;
      E.Name := Name.Substring(0, Name.Length - 1);
      E.LinkTarget := 'd/kept';
    end
    else if Name.EndsWith('/') then
    begin
      E.Kind := TTarEntryKind.Directory;
      E.Permissions := E.Permissions + [TFilePermission.fpOwnerExecute];
    end;
    W.AddEntry(E);
  end;
  W.Close;
  Result.Position := 0;
end;

// Extracts Names, and exchanges out/d just before the entry At (named without a `/` at its end).
procedure Untar(const Title: string; const Names: array of string; const At: string);
begin
  Prepare;
  try
    TTarReader.Create(TarOf(Names)).ExtractAll(
      Root + 'out',
      [],
      function(var Entry: TTarEntry): Boolean
      begin
        if Entry.Name = At then
          Exchange;
        Result := True;
      end
    );
    WriteLn(Title, ': ok');
  except
    on E: Exception do
      Show(Title, E);
  end;
  CheckOutside;
end;

begin
  if ParamCount > 0 then
    Root := ParamStr(1) + '/'
  else
  begin
    TFileSystem.Install(TMemoryFileSystem.Create);
    Root := '/work/';
  end;

  WriteLn('=== zip, links there before');
  Prepare;
  TFile.CreateSymLink(Root + 'out/up', '../outside');
  TFile.CreateSymLink(Root + 'out/absolute', Root + 'out/real');
  TFile.CreateSymLink(Root + 'out/inside', 'real');
  TFile.CreateSymLink(Root + 'out/file', '../outside/kept');
  Unzip('up/x');
  Unzip('up/deeper/x');
  Unzip('up/deeper/');
  Unzip('file');
  Unzip('any/file', False);
  Unzip('absolute/x');
  Unzip('inside/y');
  WriteLn(
    '  real: ',
    TFile.ReadAllText(Root + 'out/real/y'),
    ' ',
    TFile.Exists(Root + 'out/real/x')
  );
  CheckOutside;
  // The directory itself may be reached through a link
  TDirectory.CreateDirectory(Root + 'out/there');
  TFile.CreateSymLink(Root + 'out/way', 'there');
  TFile.WriteAllBytes(Root + 'a.zip', ZipOf(['f']).Bytes);
  TZipFile.ExtractZipFile(Root + 'a.zip', Root + 'out/way');
  WriteLn('through the path: ', TFile.ReadAllText(Root + 'out/there/f'));

  WriteLn('=== zip, a link meanwhile');
  Prepare;
  var S := ZipOf(['d/first', 'd/second', 'd/third']);
  var Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmRead);
  // The local header, the name and the data of the first entry come before
  S.After := 30 + Length('d/first') + Length('new');
  S.OnRead := Exchange;
  try
    Zip.ExtractAll(Root + 'out');
    WriteLn('ok');
  except
    on E: Exception do
      Show('all', E);
  end;
  Zip.Free;
  CheckOutside;

  WriteLn('=== tar');
  Untar('a file', ['d/first', 'd/second'], 'd/second');
  Untar('a directory', ['d/', 'd/sub/'], 'd/sub');
  Untar('the target of a hard link', ['d/kept', 'copy>'], 'copy');
  WriteLn('  copied: ', TFile.Exists(Root + 'out/copy'));
  // Its time and its permissions are set at the end
  Untar('the end', ['d/', 'last'], 'last');
end.
