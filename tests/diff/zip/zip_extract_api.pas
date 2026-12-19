// puy-test: test-fs, clock=1781000000000000000, skip-web
program ZipExtractApi;

// Extract the entries of an archive to files with TZipFile: Extract by name and by index with
// and without the subdirectories, ExtractAll, ExtractZipFile, the directory entries, a later
// entry of the same name over an earlier one, the time of an extracted file (not set), and
// ZipDirectoryContents (the order of the entries and their names relative to the directory).
// Where Puy differs from XE4 is in tests/golden/host/zip_extract_files.
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip, System.Generics.Collections;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Slashes(const S: string): string;
begin
  Result := StringReplace(S, '\', '/', [TReplaceFlag.rfReplaceAll]);
end;

procedure Append(var Names: TArray<string>; const A: array of string; const Suffix: string);
var
  I: Integer;
begin
  for I := 0 to High(A) do
  begin
    SetLength(Names, Length(Names) + 1);
    Names[High(Names)] := Slashes(A[I]) + Suffix;
  end;
end;

// The files and directories under Dir, sorted, with the contents of the files.
procedure ShowTree(const Dir: string);
var
  Names: TArray<string>;
  Name: string;
begin
  Write(Dir, ':');
  if not TDirectory.Exists(Dir) then
  begin
    WriteLn(' (missing)');
    Exit;
  end;
  Names := nil;
  Append(Names, TDirectory.GetFiles(Dir, '*', TSearchOption.soAllDirectories), '');
  Append(Names, TDirectory.GetDirectories(Dir, '*', TSearchOption.soAllDirectories), '/');
  TArray.Sort<string>(Names);
  for Name in Names do
    if Name[Length(Name)] = '/' then
      Write(' ', Name)
    else
      Write(' ', Name, '=', TFile.ReadAllText(Name));
  WriteLn;
end;

procedure ShowError(const Step: string; E: Exception);
begin
  WriteLn(Step, ': ', E.ClassName);
end;

var
  S: TMemoryStream;
  Zip: TZipFile;
  I: Integer;
  T: TDateTime;
begin
  S := TMemoryStream.Create;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Bytes('one'), 'one.txt');
  Zip.Add(Bytes(''), 'dir/');
  Zip.Add(Bytes('two'), 'dir/two.txt');
  Zip.Add(Bytes('three'), 'dir/sub/three.txt', TZipCompression.zcStored);
  Zip.Add(Bytes('again'), 'one.txt');
  Zip.Close;

  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  Zip.ExtractAll('all');
  ShowTree('all');
  Zip.Extract('dir/two.txt', 'byname');
  ShowTree('byname');
  // Without the subdirectories, XE4 needs Path to exist (Puy makes it)
  TDirectory.CreateDirectory('flat');
  Zip.Extract(3, 'flat', False);
  ShowTree('flat');
  Zip.Extract('DIR/SUB/THREE.TXT', 'flat', False);
  ShowTree('flat');
  Zip.Extract(1, 'dirs');
  ShowTree('dirs');
  Zip.Extract(1, 'dirs2', False);
  ShowTree('dirs2');
  Zip.Extract(0);
  WriteLn('current: ', TFile.ReadAllText('one.txt'));
  Zip.Extract(0, 'over');
  Zip.Extract(4, 'over');
  ShowTree('over');
  try
    Zip.Extract('none.txt', 'x');
  except
    on E: Exception do
      ShowError('missing name', E);
  end;
  try
    Zip.Extract(-1, 'x');
  except
    on E: Exception do
      ShowError('index -1', E);
  end;
  Zip.Close;
  try
    Zip.ExtractAll('x');
  except
    on E: Exception do
      ShowError('closed', E);
  end;

  // The time of an extracted file
  TFile.WriteAllText('dated.txt', 'dated');
  T := EncodeDate(2001, 2, 3) + EncodeTime(4, 5, 6, 0);
  TFile.SetLastWriteTime('dated.txt', T);
  Zip.Open('dated.zip', TZipMode.zmWrite);
  Zip.Add('dated.txt');
  Zip.Close;
  TZipFile.ExtractZipFile('dated.zip', 'dated');
  ShowTree('dated');
  WriteLn('time kept: ', TFile.GetLastWriteTime('dated/dated.txt') = T);

  // ZipDirectoryContents
  // (the names where the order of XE4's listing and the order of the code points agree)
  TDirectory.CreateDirectory('src/a');
  TDirectory.CreateDirectory('src/sub/deep');
  TFile.WriteAllText('src/b.txt', 'b');
  TFile.WriteAllText('src/a/x.txt', 'x');
  TFile.WriteAllText('src/c.txt', 'c');
  TFile.WriteAllText('src/sub/deep/y.txt', 'y');
  TZipFile.ZipDirectoryContents('dc.zip', 'src');
  Zip.Open('dc.zip', TZipMode.zmRead);
  for I := 0 to Zip.FileCount - 1 do
    WriteLn(Zip.FileNames[I], ' method=', Zip.FileInfo[I].CompressionMethod);
  Zip.Close;
  TZipFile.ZipDirectoryContents('dc2.zip', 'src/sub', TZipCompression.zcStored);
  Zip.Open('dc2.zip', TZipMode.zmRead);
  for I := 0 to Zip.FileCount - 1 do
    WriteLn(Zip.FileNames[I], ' method=', Zip.FileInfo[I].CompressionMethod);
  Zip.Close;
  TZipFile.ExtractZipFile('dc.zip', 'dcout');
  ShowTree('dcout');
  try
    TZipFile.ZipDirectoryContents('none.zip', 'nodir');
  except
    on E: Exception do
      ShowError('missing directory', E);
  end;
  try
    TZipFile.ExtractZipFile('nofile.zip', 'x');
  except
    on E: Exception do
      ShowError('missing zip', E);
  end;
  Zip.Free;
end.
