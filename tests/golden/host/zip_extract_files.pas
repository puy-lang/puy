// puy-test: test-fs, clock=1781000000000000000
program ZipExtractFiles;

// Extracting to files on the runner's file system in memory (spec/stdlib/System.Zip/README.md 6,
// 7) where Puy differs from XE4 or XE4 cannot show it: Path is made without the subdirectories
// too, an index past the end is EZipException, an entry that fails its check leaves the file
// made, and the errors of the modes and of the paths. ZipDirectoryContents writes the names in
// the order of their code points with the empty directories, leaves out the archive it writes,
// takes a Path ending with a separator, and makes no archive for a missing directory.
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip;

procedure ShowTree(const Dir: string);
begin
  Write(Dir, ':');
  if not TDirectory.Exists(Dir) then
  begin
    WriteLn(' (missing)');
    Exit;
  end;
  for var Name in TDirectory.GetFileSystemEntries(Dir, '*', TSearchOption.soAllDirectories) do
    if TDirectory.Exists(Name) then
      Write(' ', Name, '/')
    else
      Write(' ', Name, '=', TFile.ReadAllText(Name));
  WriteLn;
end;

procedure ShowError(const Step: string; E: Exception);
begin
  WriteLn(Step, ': ', E.ClassName, ': ', E.Message);
end;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

begin
  var S := TBytesStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Bytes('one'), 'a/b/one.txt', TZipCompression.zcStored);
  Zip.Add(Bytes('dir'), 'd/e/');
  try
    Zip.Extract(0, 'w');
  except
    on E: EZipException do
      ShowError('zmWrite', E);
  end;
  Zip.Close;

  // Path is made with or without the subdirectories
  Zip.Open(S, TZipMode.zmRead);
  Zip.Extract(0, 'made/deeper', False);
  ShowTree('made');
  Zip.Extract(1, 'dirs', False);
  Zip.Extract(1, 'dirs2');
  ShowTree('dirs');
  ShowTree('dirs2');
  try
    Zip.Extract(2, 'x');
  except
    on E: EZipException do
      ShowError('index 2', E);
  end;
  // An empty Path is the current directory
  Zip.Extract(0, '', False);
  WriteLn('current: ', TFile.ReadAllText('one.txt'));
  // A directory where a file should be is the error of TDirectory.CreateDirectory
  TFile.WriteAllText('afile', 'f');
  try
    Zip.Extract(0, 'afile');
  except
    on E: Exception do
      ShowError('Path is a file', E);
  end;
  // An extraction stops the stream Read returned before it
  var Stream: TStream;
  var Header: TZipHeader;
  Zip.Read(0, Stream, Header);
  WriteLn('reading ', Header.FileNameLength, ' name bytes');
  Zip.ExtractAll('again');
  try
    var B: TBytes;
    SetLength(B, 3);
    Stream.Read(B, 0, 3);
  except
    on E: EZipException do
      ShowError('stream after ExtractAll', E);
  end;
  // and so does the extraction of a directory entry, which reads no data
  Zip.Read(0, Stream, Header);
  Zip.Extract(1, 'dirs3');
  try
    var B: TBytes;
    SetLength(B, 3);
    Stream.Read(B, 0, 3);
  except
    on E: EZipException do
      ShowError('stream after a directory', E);
  end;
  Zip.Close;

  // A stored entry whose data no longer matches its CRC-32: the file made before the check failed
  // stays
  var Data := Copy(S.Bytes, 0, S.Size);
  Data[30 + Length('a/b/one.txt')] := Ord('X');
  Zip.Open(TBytesStream.Create(Data), TZipMode.zmRead);
  try
    Zip.ExtractAll('broken');
  except
    on E: EZipException do
      ShowError('broken', E);
  end;
  ShowTree('broken');
  Zip.Close;

  // zmReadWrite extracts the entries it read and those it added
  TFile.WriteAllBytes('rw.zip', Copy(S.Bytes, 0, S.Size));
  Zip.Open('rw.zip', TZipMode.zmReadWrite);
  Zip.Add(Bytes('new'), 'new.txt');
  Zip.ExtractAll('rw');
  ShowTree('rw');
  Zip.Close;

  // An empty archive makes nothing
  Zip.Open('empty.zip', TZipMode.zmWrite);
  Zip.Close;
  TZipFile.ExtractZipFile('empty.zip', 'nothing');
  WriteLn('nothing: ', TDirectory.Exists('nothing'));

  // ZipDirectoryContents leaves out the archive it writes, there before or not
  TDirectory.CreateDirectory('src/sub');
  TFile.WriteAllText('src/sub/x.txt', 'x');
  TFile.WriteAllText('src/self.zip', 'old');
  TZipFile.ZipDirectoryContents('src/self.zip', 'src');
  Zip.Open('src/self.zip', TZipMode.zmRead);
  WriteLn('self: ', string.Join(', ', Zip.FileNames));
  Zip.Close;
  TZipFile.ZipDirectoryContents('src/self.zip', '/work/src/', TZipCompression.zcStored);
  Zip.Open('src/self.zip', TZipMode.zmRead);
  WriteLn('self again: ', string.Join(', ', Zip.FileNames), ' method ',
    Zip.FileInfo[0].CompressionMethod);
  Zip.Close;
  // The order of the code points, and the empty directories as entries of their own
  TDirectory.CreateDirectory('order/a');
  TDirectory.CreateDirectory('order/empty/inner');
  TDirectory.CreateDirectory('order/full');
  var Files: TArray<string> := ['order/b.txt', 'order/a-b.txt', 'order/a/x.txt', 'order/C.txt',
    'order/full/f.txt'];
  for var Name in Files do
    TFile.WriteAllText(Name, Name);
  TFile.SetLastWriteTime('order/empty/inner', EncodeDate(2020, 1, 2));
  TZipFile.ZipDirectoryContents('order.zip', 'order');
  Zip.Open('order.zip', TZipMode.zmRead);
  for var I := 0 to Zip.FileCount - 1 do
    WriteLn(Zip.FileNames[I], ' method ', Zip.FileInfo[I].CompressionMethod, ' size ',
      Zip.FileInfo[I].UncompressedSize, ' time ', IntToHex(Zip.FileInfo[I].ModifiedDateTime, 8));
  Zip.ExtractAll('order2');
  Zip.Close;
  ShowTree('order2');
  try
    TZipFile.ZipDirectoryContents('none.zip', 'nodir');
  except
    on E: Exception do
      ShowError('missing directory', E);
  end;
  WriteLn('none.zip: ', TFile.Exists('none.zip'));
  // A directory whose only file is the archive is empty, the first time and the next
  TDirectory.CreateDirectory('only/inner');
  for var Run := 1 to 2 do
  begin
    TZipFile.ZipDirectoryContents('only/inner/self.zip', 'only');
    Zip.Open('only/inner/self.zip', TZipMode.zmRead);
    WriteLn('only ', Run, ': ', string.Join(', ', Zip.FileNames));
    Zip.Close;
  end;
  // Names that write but do not extract
  TFile.WriteAllText('only/CON', 'c');
  TZipFile.ZipDirectoryContents('con.zip', 'only');
  try
    TZipFile.ExtractZipFile('con.zip', 'conout');
  except
    on E: EZipException do
      ShowError('CON', E);
  end;
  // The method is checked before the archive is made, with files or without
  try
    TZipFile.ZipDirectoryContents('x.zip', 'only/inner', TZipCompression.zcBZIP2);
  except
    on E: EZipException do
      ShowError('BZIP2 no files', E);
  end;
  WriteLn('x.zip: ', TFile.Exists('x.zip'));
  try
    TZipFile.ZipDirectoryContents('x.zip', 'src', TZipCompression.zcBZIP2);
  except
    on E: EZipException do
      ShowError('BZIP2', E);
  end;
  Zip.Free;
end.
