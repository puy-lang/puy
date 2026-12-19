// puy-test: test-fs, clock=1781000000000000000, skip-web
program ZipWriteApi;

// Write archives with TZipFile and read them back: zmWrite to a stream (stored and deflated
// entries, empty ones, the list while writing, comments), zmReadWrite to add to it, Add from a
// stream's position, UTF-8 and ASCII names, and files by name (the time of the file, the default
// name of the entry, appending, a missing file). The times of now and the compressed sizes of
// DEFLATE (another encoder than Delphi's) are not shown.
uses
  System.SysUtils, System.Classes, System.IOUtils, System.Zip;

procedure ShowError(const Step: string; E: Exception);
begin
  WriteLn(Step, ': ', E.ClassName);
end;

procedure ShowHeader(const Name: string; const H: TZipHeader);
begin
  Write(Name, ': made=', H.MadeByVersion, ' required=', H.RequiredVersion, ' flag=', H.Flag,
    ' method=', H.CompressionMethod, ' crc=', H.CRC32);
  if H.CompressionMethod = 0 then
    Write(' sizes=', H.CompressedSize, '/', H.UncompressedSize)
  else
    Write(' size=', H.UncompressedSize);
  WriteLn(' name=', H.FileNameLength, ' extra=', H.ExtraFieldLength, ' comment=',
    H.FileCommentLength, ' attributes=', H.InternalAttributes, '/', H.ExternalAttributes);
end;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

function Text(const B: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(B);
end;

procedure ShowArchive(S: TStream);
var
  Zip: TZipFile;
  B: TBytes;
  I: Integer;
begin
  S.Position := 0;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmRead);
  WriteLn('entries: ', Zip.FileCount, ', comment: ', Zip.Comment);
  for I := 0 to Zip.FileCount - 1 do
  begin
    ShowHeader(Zip.FileNames[I], Zip.FileInfo[I]);
    Zip.Read(I, B);
    WriteLn('  [', Text(B), ']');
  end;
  Zip.Close;
  Zip.Free;
end;

var
  Zip: TZipFile;
  S, Src: TBytesStream;
  B: TBytes;
  Names: TArray<string>;
  Infos: TArray<TZipHeader>;
begin
  // zmWrite to a stream
  S := TBytesStream.Create;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  WriteLn('mode: ', Ord(Zip.Mode), ', UTF8Support: ', Zip.UTF8Support);
  Zip.Add(Bytes('hello'), 'a.txt', TZipCompression.zcStored);
  Zip.Add(Bytes('deflated text, deflated text, deflated text'), 'dir/b.txt');
  Zip.Add(Bytes(''), 'empty.txt', TZipCompression.zcDeflate);
  Zip.Add(Bytes(''), 'empty0.txt', TZipCompression.zcStored);
  WriteLn('while writing: ', Zip.FileCount, ' ', Zip.IndexOf('DIR/B.TXT'));
  Names := Zip.FileNames;
  Infos := Zip.FileInfos;
  WriteLn('names: ', Names[0], ' ', Names[1], ' ', Names[2], ' ', Names[3], ', infos: ',
    Length(Infos), ', empty deflated: ', Zip.FileInfo[2].CompressedSize);
  try
    Zip.Read(0, B);
  except
    on E: Exception do
      ShowError('Read while writing', E);
  end;
  try
    Zip.Add(Bytes('x'), 'b.bz2', TZipCompression.zcBZIP2);
  except
    on E: Exception do
      ShowError('BZIP2', E);
  end;
  try
    Zip.UTF8Support := False;
  except
    on E: Exception do
      ShowError('UTF8Support after an entry', E);
  end;
  Zip.Comment := 'archive comment';
  Zip.FileComment[0] := 'first';
  WriteLn('comments: ', Zip.Comment, ', ', Zip.FileComment[0], ', count: ', Zip.FileCount);
  Zip.Close;
  WriteLn('closed: ', Ord(Zip.Mode));
  try
    Zip.Add(Bytes('x'), 'c.txt');
  except
    on E: Exception do
      ShowError('Add when closed', E);
  end;
  try
    Zip.Comment := 'x';
  except
    on E: Exception do
      ShowError('Comment when closed', E);
  end;
  ShowArchive(S);

  // Setting in zmRead
  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  try
    Zip.Add(Bytes('x'), 'c.txt');
  except
    on E: Exception do
      ShowError('Add for reading', E);
  end;
  try
    Zip.Comment := 'x';
  except
    on E: Exception do
      ShowError('Comment for reading', E);
  end;
  try
    Zip.FileComment[0] := 'x';
  except
    on E: Exception do
      ShowError('FileComment for reading', E);
  end;
  try
    Zip.UTF8Support := False;
  except
    on E: Exception do
      ShowError('UTF8Support for reading', E);
  end;
  Zip.Close;
  Zip.Free;

  // zmReadWrite: the entries are kept, the new ones read, the comments changed
  S.Position := 0;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmReadWrite);
  WriteLn('read-write: ', Ord(Zip.Mode), ' ', Zip.FileCount);
  Zip.Add(Bytes('more data, more data, more data'), 'dir/more.txt');
  Zip.Add(Bytes('again'), 'a.txt', TZipCompression.zcStored);
  Zip.Read(0, B);
  Write('read: [', Text(B), '] ');
  Zip.Read(4, B);
  WriteLn('[', Text(B), '], IndexOf: ', Zip.IndexOf('a.txt'), ' ', Zip.FileCount);
  Zip.Comment := 'changed';
  Zip.FileComment[1] := 'second';
  Zip.Close;
  Zip.Free;
  ShowArchive(S);

  // Add(TStream) reads from the stream's position to its end
  Src := TBytesStream.Create(Bytes('0123456789'));
  Src.Position := 4;
  S := TBytesStream.Create;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Src, 'part.txt', TZipCompression.zcStored);
  Zip.Add(Src, 'rest.txt');
  WriteLn('source position: ', Src.Position);
  Zip.Close;
  Zip.Free;
  ShowArchive(S);

  // Names in UTF-8 (bit 11, even for ASCII), and in ASCII without it
  S := TBytesStream.Create;
  Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Bytes('x'), 'ascii.txt', TZipCompression.zcStored);
  Zip.Add(Bytes('y'), #$65E5#$672C'.txt', TZipCompression.zcStored);
  Zip.Close;
  ShowArchive(S);
  S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.UTF8Support := False;
  WriteLn('UTF8Support: ', Zip.UTF8Support);
  Zip.Add(Bytes('z'), 'plain.txt', TZipCompression.zcStored);
  Zip.Close;
  Zip.Free;
  ShowArchive(S);

  // Files: the time of the file and its name as the default
  TFile.WriteAllText('one.txt', 'file one');
  TFile.SetLastWriteTime('one.txt', EncodeDate(2021, 6, 15) + EncodeTime(10, 20, 34, 0));
  Zip := TZipFile.Create;
  Zip.Open('out.zip', TZipMode.zmWrite);
  Zip.Add('one.txt');
  Zip.Add('one.txt', 'named.txt', TZipCompression.zcStored);
  try
    Zip.Add('missing.txt');
  except
    on E: Exception do
      ShowError('missing file', E);
  end;
  WriteLn('time: ', IntToHex(Zip.FileInfo[0].ModifiedDateTime, 8), ' ',
    IntToHex(Zip.FileInfo[1].ModifiedDateTime, 8), ', count: ', Zip.FileCount);
  Zip.Close;
  Zip.Open('out.zip', TZipMode.zmReadWrite);
  Zip.Add(Bytes('appended'), 'app.txt', TZipCompression.zcStored);
  Zip.Close;
  Zip.Open('out.zip', TZipMode.zmRead);
  Names := Zip.FileNames;
  Zip.Read('app.txt', B);
  WriteLn('file: ', Zip.FileCount, ' ', Names[0], ' ', Names[1], ' ', Names[2], ' [', Text(B),
    ']');
  Zip.Close;
  try
    Zip.Open('nofile.zip', TZipMode.zmReadWrite);
  except
    on E: Exception do
      ShowError('read-write a missing file', E);
  end;
  Zip.Free;
  WriteLn('valid: ', TZipFile.IsValid('out.zip'));
end.
