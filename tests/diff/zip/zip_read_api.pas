program ZipReadApi;

// Read an archive made by another tool (two stored entries, a deflated entry, a directory and
// an empty deflated entry, comments) from a stream: the list, the headers, the contents, the
// two forms of Read, IndexOf, the closed state and the names of the compression methods.
uses
  System.SysUtils, System.Classes, System.ZLib, System.Zip;

const
  ArchiveData: array[0..435] of Byte = (
    $50, $4B, $03, $04, $14, $00, $00, $00, $00, $00, $8F, $52, $CF, $52, $9C, $E7, $E1, $1C,
    $0A, $00, $00, $00, $0A, $00, $00, $00, $05, $00, $00, $00, $61, $2E, $74, $78, $74, $68,
    $65, $6C, $6C, $6F, $2C, $20, $7A, $69, $70, $50, $4B, $03, $04, $14, $00, $00, $00, $08,
    $00, $8F, $52, $CF, $52, $FB, $23, $7F, $2A, $13, $00, $00, $00, $E0, $00, $00, $00, $09,
    $00, $00, $00, $64, $69, $72, $2F, $62, $2E, $74, $78, $74, $F3, $4F, $CA, $4A, $4D, $2E,
    $51, $08, $48, $2C, $4E, $4E, $CC, $51, $F0, $1F, $76, $3C, $00, $50, $4B, $03, $04, $14,
    $00, $00, $00, $00, $00, $8F, $52, $CF, $52, $00, $00, $00, $00, $00, $00, $00, $00, $00,
    $00, $00, $00, $04, $00, $00, $00, $64, $69, $72, $2F, $50, $4B, $03, $04, $14, $00, $00,
    $00, $08, $00, $8F, $52, $CF, $52, $00, $00, $00, $00, $02, $00, $00, $00, $00, $00, $00,
    $00, $09, $00, $00, $00, $65, $6D, $70, $74, $79, $2E, $74, $78, $74, $03, $00, $50, $4B,
    $01, $02, $14, $03, $14, $00, $00, $00, $00, $00, $8F, $52, $CF, $52, $9C, $E7, $E1, $1C,
    $0A, $00, $00, $00, $0A, $00, $00, $00, $05, $00, $00, $00, $0B, $00, $00, $00, $00, $00,
    $00, $00, $80, $01, $00, $00, $00, $00, $61, $2E, $74, $78, $74, $66, $69, $72, $73, $74,
    $20, $65, $6E, $74, $72, $79, $50, $4B, $01, $02, $14, $03, $14, $00, $00, $00, $08, $00,
    $8F, $52, $CF, $52, $FB, $23, $7F, $2A, $13, $00, $00, $00, $E0, $00, $00, $00, $09, $00,
    $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $80, $01, $2D, $00, $00, $00, $64, $69,
    $72, $2F, $62, $2E, $74, $78, $74, $50, $4B, $01, $02, $14, $03, $14, $00, $00, $00, $00,
    $00, $8F, $52, $CF, $52, $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $04,
    $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $00, $80, $01, $67, $00, $00, $00, $64,
    $69, $72, $2F, $50, $4B, $01, $02, $14, $03, $14, $00, $00, $00, $08, $00, $8F, $52, $CF,
    $52, $00, $00, $00, $00, $02, $00, $00, $00, $00, $00, $00, $00, $09, $00, $00, $00, $00,
    $00, $00, $00, $00, $00, $00, $00, $80, $01, $89, $00, $00, $00, $65, $6D, $70, $74, $79,
    $2E, $74, $78, $74, $50, $4B, $05, $06, $00, $00, $00, $00, $04, $00, $04, $00, $DE, $00,
    $00, $00, $B2, $00, $00, $00, $0E, $00, $73, $61, $6D, $70, $6C, $65, $20, $61, $72, $63,
    $68, $69, $76, $65
  );

function ArchiveBytes: TBytes;
var
  I: Integer;
begin
  SetLength(Result, Length(ArchiveData));
  for I := 0 to High(ArchiveData) do
    Result[I] := ArchiveData[I];
end;

function AsText(const B: TBytes): string;
begin
  Result := TEncoding.ASCII.GetString(B);
end;

procedure ShowHeader(const H: TZipHeader);
begin
  WriteLn('  required=', H.RequiredVersion, ' flag=', H.Flag, ' method=', H.CompressionMethod,
    ' time=', H.ModifiedDateTime, ' crc=', H.CRC32, ' sizes=', H.CompressedSize, '/',
    H.UncompressedSize, ' name=', H.FileNameLength, ':', AsText(H.FileName), ' extra=',
    H.ExtraFieldLength);
end;

procedure ShowError(const Step: string; E: Exception);
begin
  WriteLn(Step, ': ', E.ClassName);
end;

var
  Zip: TZipFile;
  Source: TBytesStream;
  Names: TArray<string>;
  Infos: TArray<TZipHeader>;
  Info: TZipHeader;
  Bytes: TBytes;
  Stream: TStream;
  Buffer: TBytes;
  I, Count: Integer;
  C: TZipCompression;
begin
  Source := TBytesStream.Create(ArchiveBytes);
  Zip := TZipFile.Create;
  WriteLn('mode before open: ', Ord(Zip.Mode));
  Zip.Open(Source, TZipMode.zmRead);
  WriteLn('mode: ', Ord(Zip.Mode), ' count: ', Zip.FileCount);
  WriteLn('comment: ', Zip.Comment, ', first entry: ', Zip.FileComment[0]);
  Names := Zip.FileNames;
  Infos := Zip.FileInfos;
  for I := 0 to Zip.FileCount - 1 do
  begin
    WriteLn(I, ' ', Names[I]);
    Info := Zip.FileInfo[I];
    WriteLn('  made=', Info.MadeByVersion and $FF, ' method=', Info.CompressionMethod,
      ' crc=', Info.CRC32, ' sizes=', Info.CompressedSize, '/', Info.UncompressedSize,
      ' offset=', Info.LocalHeaderOffset, ' time=', Info.ModifiedDateTime);
    WriteLn('  name=', Info.FileNameLength, ':', AsText(Info.FileName), ' comment=',
      Info.FileCommentLength, ' same=', Infos[I].CRC32 = Info.CRC32);
    Zip.Read(I, Bytes);
    WriteLn('  read ', Length(Bytes), ': ', Copy(AsText(Bytes), 1, 20));
  end;

  Zip.Read('dir/b.txt', Bytes);
  WriteLn('by name: ', Length(Bytes));
  WriteLn('IndexOf: ', Zip.IndexOf('a.txt'), ' ', Zip.IndexOf('DIR/B.TXT'), ' ',
    Zip.IndexOf('dir.txt'), ' ', Zip.IndexOf('missing'), ' ', Zip.IndexOf('dir/'));

  Zip.Read('dir/b.txt', Stream, Info);
  WriteLn('stream: ', Stream is TZDecompressionStream);
  ShowHeader(Info);
  SetLength(Buffer, 300);
  Count := 0;
  repeat
    I := Stream.Read(Buffer, Count, Length(Buffer) - Count);
    Inc(Count, I);
  until I = 0;
  WriteLn('  stream read ', Count, ': ', Copy(AsText(Copy(Buffer, 0, Count)), 1, 28));

  Zip.Read(0, Stream, Info);
  ShowHeader(Info);
  SetLength(Buffer, 4);
  Stream.Read(Buffer, 0, 4);
  WriteLn('  stored stream: ', AsText(Buffer));

  try
    Zip.Read('missing', Bytes);
  except
    on E: Exception do
      ShowError('missing name', E);
  end;
  try
    Zip.Read(-1, Bytes);
  except
    on E: Exception do
      ShowError('index -1', E);
  end;

  Zip.Close;
  WriteLn('closed: ', Ord(Zip.Mode));
  try
    WriteLn(Zip.FileCount);
  except
    on E: Exception do
      ShowError('FileCount when closed', E);
  end;
  try
    Names := Zip.FileNames;
  except
    on E: Exception do
      ShowError('FileNames when closed', E);
  end;
  try
    Infos := Zip.FileInfos;
  except
    on E: Exception do
      ShowError('FileInfos when closed', E);
  end;
  try
    Zip.Read(0, Bytes);
  except
    on E: Exception do
      ShowError('Read when closed', E);
  end;
  Zip.Close;

  // Opening again reads the same stream (from its start: XE4 reads the archive as it should
  // only from there)
  Source.Position := 0;
  Zip.Open(Source, TZipMode.zmRead);
  WriteLn('again: ', Zip.FileCount);
  Zip.Free;

  for C := Low(TZipCompression) to High(TZipCompression) do
    if C in [TZipCompression.zcStored .. TZipCompression.zcPKImplode,
        TZipCompression.zcBZIP2, TZipCompression.zcLZMA, TZipCompression.zcTERSE,
        TZipCompression.zcLZ77, TZipCompression.zcWavePack, TZipCompression.zcPPMdI1] then
      WriteLn(Ord(C), ' ', TZipCompressionToString(C));
end.
