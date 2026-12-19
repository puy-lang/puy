// puy-test: clock=1781000000000000000, tz-offset=32400
program ZipWriteFormats;

// The bytes TZipFile writes (spec/stdlib/System.Zip/README.md 4): the local headers with their
// sizes, the central directory and the end record, the DOS time of now in the local time
// (2026-06-09 19:13:20 at UTC+9), bit 11 with UTF8Support and without it. zmWrite writes from
// the start of the stream whatever its position and cuts what follows; zmReadWrite keeps the
// entries and cuts the old central directory; a large entry round-trips through DEFLATE.
uses
  System.SysUtils, System.Classes, System.Zip;

procedure Dump(const What: string; S: TBytesStream);
begin
  var B := S.Bytes;
  Write(What, ' (', Length(B), '):');
  for var I := 0 to High(B) do
  begin
    if I mod 24 = 0 then
    begin
      WriteLn;
      Write(' ');
    end;
    Write(' ', IntToHex(B[I], 2));
  end;
  WriteLn;
end;

function Same(const A, B: TBytes): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
  Result := True;
end;

function Bytes(const S: string): TBytes;
begin
  Result := TEncoding.UTF8.GetBytes(S);
end;

begin
  var S := TBytesStream.Create;
  var Zip := TZipFile.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.Add(Bytes('hello'), 'a.txt', TZipCompression.zcStored);
  Zip.Add(Bytes(''), 'e.txt');
  Zip.FileComment[0] := 'one';
  Zip.Comment := 'zip';
  WriteLn('time: ', IntToHex(Zip.FileInfo[0].ModifiedDateTime, 8));
  Zip.Close;
  Dump('stored and empty', S);

  // From the start of a stream at position 3, and what was after the archive is cut
  S := TBytesStream.Create;
  S.Size := 300;
  S.Position := 3;
  Zip.Open(S, TZipMode.zmWrite);
  // Close forgets the comment of the last archive
  WriteLn('comment of a new archive: [', Zip.Comment, ']');
  Zip.UTF8Support := False;
  Zip.Add(Bytes('z'), 'p.txt', TZipCompression.zcStored);
  Zip.Close;
  Dump('at position 3, without UTF-8', S);

  // zmReadWrite: a shorter comment, so the stream is cut after the new end record
  S.Position := 0;
  Zip.Open(S, TZipMode.zmReadWrite);
  // Kept from the last archive, and fixed now that the archive has an entry
  WriteLn('UTF8Support kept: ', Zip.UTF8Support);
  Zip.Add(Bytes('q'), 'q.txt', TZipCompression.zcStored);
  Zip.Close;
  Dump('read-write', S);

  // An entry stream from before an Add stops; a large entry round-trips
  S := TBytesStream.Create;
  Zip.Open(S, TZipMode.zmWrite);
  Zip.UTF8Support := True;
  var Big: TBytes;
  SetLength(Big, 200000);
  for var I := 0 to High(Big) do
    Big[I] := Byte((I * 7) mod 251);
  Zip.Add(Big, 'big.bin');
  Zip.Add(Big, 'big-stored.bin', TZipCompression.zcStored);
  Zip.Close;
  S.Position := 0;
  Zip.Open(S, TZipMode.zmReadWrite);
  var Stream: TStream;
  var Header: TZipHeader;
  Zip.Read('big.bin', Stream, Header);
  WriteLn('local header: method ', Header.CompressionMethod, ', flag ', Header.Flag);
  Zip.Add(Bytes('later'), 'later.txt');
  var Chunk: TBytes;
  SetLength(Chunk, 10);
  try
    Stream.Read(Chunk, 0, 10);
  except
    on E: EZipException do
      WriteLn('stream after Add: ', E.Message);
  end;
  var Back: TBytes;
  Zip.Read('big.bin', Back);
  WriteLn('big: ', Zip.FileInfo[0].UncompressedSize, ' bytes, compressed smaller: ',
    Zip.FileInfo[0].CompressedSize < 200000, ', same: ', Same(Back, Big));
  Zip.Read(2, Back);
  WriteLn('later: ', TEncoding.UTF8.GetString(Back), ', crc: ',
    IntToHex(Zip.FileInfo[2].CRC32, 8));
  Zip.Close;
  S.Position := 0;
  Zip.Open(S, TZipMode.zmRead);
  WriteLn('read again: ', Zip.FileCount, ' ', Zip.FileNames[2]);
  Zip.Free;
end.
