program ZipReadErrors;

// Broken archives and entries, the limits of MaxTotalSize and MaxFileCount, and the mode
// zmClosed: each reports EZipException (or the error of the argument),
// and an archive that fails to open leaves the TZipFile closed.
uses
  System.SysUtils, System.Classes, System.ZLib, System.Zip;

// Builds archives entry by entry, so that a case can make Zip64 archives, data descriptors,
// names in other encodings and broken archives.
type
  TItem = record
    Name: TBytes;
    Comment: TBytes;
    Flag: Word;
    Method: Word;
    Crc: Cardinal;
    Size: Int64;
    Data: TBytes;
    // Write a data descriptor (flag bit 3), with its signature or not
    Descriptor: Boolean;
    DescriptorSignature: Boolean;
    Offset: Int64;
  end;

function Crc32(const Data: TBytes): Cardinal;
begin
  var Crc: Cardinal := $FFFFFFFF;
  for var B in Data do
  begin
    Crc := Crc xor B;
    for var K := 1 to 8 do
      if (Crc and 1) <> 0 then
        Crc := (Crc shr 1) xor $EDB88320
      else
        Crc := Crc shr 1;
  end;
  Result := not Crc;
end;

function RawDeflate(const Data: TBytes): TBytes;
begin
  var Sink := TBytesStream.Create;
  var Encoder := TZCompressionStream.Create(Sink, TZCompressionLevel.zcDefault, -15);
  Encoder.Write(Data, 0, Length(Data));
  Encoder.Close;
  Result := Copy(Sink.Bytes, 0, Sink.Size);
end;

function ItemOf(const Name: TBytes; const Content: TBytes; Method: Word): TItem;
begin
  Result := Default(TItem);
  Result.Name := Name;
  Result.Method := Method;
  Result.Crc := Crc32(Content);
  Result.Size := Length(Content);
  if Method = 8 then
    Result.Data := RawDeflate(Content)
  else
    Result.Data := Content;
end;

function Item(const Name, Content: string; Method: Word = 0): TItem;
begin
  Result := ItemOf(TEncoding.UTF8.GetBytes(Name), TEncoding.UTF8.GetBytes(Content), Method);
end;

procedure Put16(S: TStream; V: Cardinal);
begin
  S.WriteData(Word(V and $FFFF));
end;

procedure Put32(S: TStream; V: Cardinal);
begin
  S.WriteData(V);
end;

procedure Put64(S: TStream; const V: Int64);
begin
  S.WriteData(V);
end;

procedure PutBytes(S: TStream; const B: TBytes);
begin
  if Length(B) > 0 then
    S.Write(B, 0, Length(B));
end;

// The archive of Items: Zip64 puts every size and offset in the Zip64 fields and records.
function Archive(const Items: TArray<TItem>; const Comment: TBytes; Zip64: Boolean): TBytes;
begin
  var S := TBytesStream.Create;
  var List := Copy(Items);
  for var I := 0 to High(List) do
  begin
    List[I].Offset := S.Position;
    var It := List[I];
    var Flag := It.Flag;
    if It.Descriptor then
      Flag := Flag or 8;
    Put32(S, $04034B50);
    Put16(S, 45);
    Put16(S, Flag);
    Put16(S, It.Method);
    Put32(S, $52CF528F);
    if It.Descriptor then
    begin
      Put32(S, 0);
      Put32(S, 0);
      Put32(S, 0);
    end
    else if Zip64 then
    begin
      Put32(S, It.Crc);
      Put32(S, $FFFFFFFF);
      Put32(S, $FFFFFFFF);
    end
    else
    begin
      Put32(S, It.Crc);
      Put32(S, Length(It.Data));
      Put32(S, Cardinal(It.Size));
    end;
    Put16(S, Length(It.Name));
    if Zip64 and not It.Descriptor then
      Put16(S, 20)
    else
      Put16(S, 0);
    PutBytes(S, It.Name);
    if Zip64 and not It.Descriptor then
    begin
      Put16(S, 1);
      Put16(S, 16);
      Put64(S, It.Size);
      Put64(S, Length(It.Data));
    end;
    PutBytes(S, It.Data);
    if It.Descriptor then
    begin
      if It.DescriptorSignature then
        Put32(S, $08074B50);
      Put32(S, It.Crc);
      if Zip64 then
      begin
        Put64(S, Length(It.Data));
        Put64(S, It.Size);
      end
      else
      begin
        Put32(S, Length(It.Data));
        Put32(S, Cardinal(It.Size));
      end;
    end;
  end;
  var CentralStart := S.Position;
  for var It in List do
  begin
    var Flag := It.Flag;
    if It.Descriptor then
      Flag := Flag or 8;
    Put32(S, $02014B50);
    Put16(S, 45);
    Put16(S, 45);
    Put16(S, Flag);
    Put16(S, It.Method);
    Put32(S, $52CF528F);
    Put32(S, It.Crc);
    if Zip64 then
    begin
      Put32(S, $FFFFFFFF);
      Put32(S, $FFFFFFFF);
    end
    else
    begin
      Put32(S, Length(It.Data));
      Put32(S, Cardinal(It.Size));
    end;
    Put16(S, Length(It.Name));
    if Zip64 then
      Put16(S, 28)
    else
      Put16(S, 0);
    Put16(S, Length(It.Comment));
    Put16(S, 0);
    Put16(S, 0);
    Put32(S, 0);
    if Zip64 then
      Put32(S, $FFFFFFFF)
    else
      Put32(S, Cardinal(It.Offset));
    PutBytes(S, It.Name);
    if Zip64 then
    begin
      Put16(S, 1);
      Put16(S, 24);
      Put64(S, It.Size);
      Put64(S, Length(It.Data));
      Put64(S, It.Offset);
    end;
    PutBytes(S, It.Comment);
  end;
  var CentralSize := S.Position - CentralStart;
  if Zip64 then
  begin
    var RecordStart := S.Position;
    Put32(S, $06064B50);
    Put64(S, 44);
    Put16(S, 45);
    Put16(S, 45);
    Put32(S, 0);
    Put32(S, 0);
    Put64(S, Length(List));
    Put64(S, Length(List));
    Put64(S, CentralSize);
    Put64(S, CentralStart);
    Put32(S, $07064B50);
    Put32(S, 0);
    Put64(S, RecordStart);
    Put32(S, 1);
  end;
  Put32(S, $06054B50);
  Put16(S, 0);
  Put16(S, 0);
  if Zip64 then
  begin
    Put16(S, $FFFF);
    Put16(S, $FFFF);
    Put32(S, $FFFFFFFF);
    Put32(S, $FFFFFFFF);
  end
  else
  begin
    Put16(S, Length(List));
    Put16(S, Length(List));
    Put32(S, Cardinal(CentralSize));
    Put32(S, Cardinal(CentralStart));
  end;
  Put16(S, Length(Comment));
  PutBytes(S, Comment);
  Result := Copy(S.Bytes, 0, S.Size);
end;

function OpenBytes(const Data: TBytes): TZipFile;
begin
  Result := TZipFile.Create;
  try
    Result.Open(TBytesStream.Create(Data), TZipMode.zmRead);
  except
    Result.Free;
    raise;
  end;
end;

function Text(const B: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(B);
end;

procedure TryOpen(const Step: string; const Data: TBytes);
begin
  var Zip := TZipFile.Create;
  try
    Zip.Open(TBytesStream.Create(Data), TZipMode.zmRead);
    WriteLn(Step, ': opened, ', Zip.FileCount, ' entries');
  except
    on E: Exception do
      WriteLn(Step, ': ', E.ClassName, ': ', E.Message, ' (mode ', Ord(Zip.Mode), ')');
  end;
  Zip.Free;
end;

procedure TryRead(const Step: string; const Data: TBytes);
begin
  var Zip := OpenBytes(Data);
  try
    var Bytes: TBytes;
    Zip.Read(0, Bytes);
    WriteLn(Step, ': read ', Length(Bytes), ' bytes');
  except
    on E: Exception do
      WriteLn(Step, ': ', E.ClassName, ': ', E.Message);
  end;
  // The stream form checks the same
  try
    var Stream: TStream;
    var Header: TZipHeader;
    Zip.Read(0, Stream, Header);
    Assert(Header.CompressionMethod <= 12);
    var Buffer: TBytes;
    SetLength(Buffer, 100);
    while Stream.Read(Buffer, 0, 100) > 0 do
    begin
    end;
    WriteLn(Step, ': stream read');
  except
    on E: Exception do
      WriteLn(Step, ' (stream): ', E.ClassName);
  end;
  Zip.Free;
end;

begin
  var Extra: TBytes := [1, 2, 3];
  var Good := Item('good.txt', 'good content', 8);
  var Valid := Archive([Good], [], False);

  WriteLn('archives:');
  TryOpen('empty', []);
  TryOpen('not a zip', TEncoding.UTF8.GetBytes(StringOfChar('x', 100)));
  TryOpen('truncated', Copy(Valid, 0, Length(Valid) - 1));
  TryOpen('cut at the start', Copy(Valid, 10, Length(Valid)));
  TryOpen('data before the archive', Extra + Valid);
  // The archive is read from the start of the stream, wherever its position is
  var AtEnd := TBytesStream.Create(Valid);
  AtEnd.Position := AtEnd.Size;
  var Zip := TZipFile.Create;
  Zip.Open(AtEnd, TZipMode.zmRead);
  var Content: TBytes;
  Zip.Read(0, Content);
  WriteLn('position at the end: ', Zip.FileNames[0], ' ', Text(Content));
  Zip.Free;
  TryOpen('data after the archive', Valid + Extra);
  var Data := Copy(Valid);
  Data[Length(Data) - 22 + 4] := 1;
  TryOpen('second disk', Data);
  Data := Copy(Valid);
  Data[Length(Data) - 22 + 8] := 2;
  TryOpen('entry counts differ', Data);
  Data := Copy(Valid);
  Data[Length(Data) - 22 - 46 - 8] := Ord('X');
  TryOpen('central header signature', Data);
  Data := Copy(Valid);
  Data[Length(Data) - 22 + 12] := 47;
  TryOpen('central directory size', Data);
  var Far := Good;
  var Moved := Archive([Far], [], False);
  // The offset of the local header points into the central directory
  Moved[Length(Moved) - 22 - 46 - Length(Good.Name) + 42] := 60;
  TryOpen('local header offset', Moved);
  var Z64 := Archive([Good], [], True);
  Z64[Length(Z64) - 22 - 20 - 56] := 0;
  TryOpen('Zip64 record signature', Z64);
  Z64 := Archive([Good], [], True);
  Z64[Length(Z64) - 22 - 20 + 16] := 2;
  TryOpen('Zip64 disks', Z64);
  Z64 := Archive([Good], [], True);
  // A size of the Zip64 field beyond High(Int64)
  Z64[Length(Z64) - 22 - 20 - 56 - 28 + 4 + 7] := $80;
  TryOpen('Zip64 size', Z64);

  WriteLn('entries:');
  Data := Copy(Valid);
  Data[30] := Ord('G');
  TryRead('local name', Data);
  Data := Copy(Valid);
  Data[0] := 0;
  TryRead('local signature', Data);
  Data := Copy(Valid);
  Data[8] := 0;
  TryRead('local method', Data);
  var Locked := Good;
  Locked.Flag := 1;
  TryRead('encrypted', Archive([Locked], [], False));
  var Strong := Good;
  Strong.Flag := 64;
  TryRead('strong encryption', Archive([Strong], [], False));
  var Bzip := Good;
  Bzip.Method := 12;
  TryRead('BZIP2', Archive([Bzip], [], False));
  var BadCrc := Good;
  BadCrc.Crc := BadCrc.Crc xor 1;
  TryRead('CRC-32', Archive([BadCrc], [], False));
  // A stream that failed fails again on the next read, rather than ending
  var StoredBadCrc := Item('stored.txt', 'stored');
  StoredBadCrc.Crc := StoredBadCrc.Crc xor 1;
  var Twice := OpenBytes(Archive([BadCrc, StoredBadCrc], [], False));
  for var Index := 0 to 1 do
  begin
    var Failing: TStream;
    var FailingHeader: TZipHeader;
    Twice.Read(Index, Failing, FailingHeader);
    var Scratch: TBytes;
    SetLength(Scratch, 100);
    for var Round := 1 to 2 do
      try
        WriteLn('unexpected read: ', Failing.Read(Scratch, 0, 100));
      except
        on E: EZipException do
          WriteLn(Text(FailingHeader.FileName), ' read ', Round, ': ', E.Message);
      end;
  end;
  Twice.Free;
  var Short := Good;
  Short.Size := 5;
  TryRead('more data than the size', Archive([Short], [], False));
  var Long := Good;
  Long.Size := 50;
  TryRead('less data than the size', Archive([Long], [], False));
  var StoredLong := Item('stored.txt', 'stored');
  StoredLong.Size := 10;
  TryRead('stored sizes differ', Archive([StoredLong], [], False));
  var Broken := Good;
  Broken.Data := Copy(Broken.Data);
  Broken.Data[0] := $FF;
  TryRead('broken DEFLATE data', Archive([Broken], [], False));
  var Cut := Good;
  Cut.Data := Copy(Cut.Data, 0, 3);
  TryRead('DEFLATE data cut short', Archive([Cut], [], False));
  var Lost := Good;
  Lost.Descriptor := True;
  Data := Archive([Lost], [], False);
  // The central directory says the data is 6 bytes longer: no room left for the descriptor
  var SizeAt := Length(Data) - 22 - 46 - Length(Lost.Name) + 20;
  Data[SizeAt] := Data[SizeAt] + 6;
  TryRead('descriptor missing', Data);

  WriteLn('limits:');
  // A bomb: a megabyte of zeros in a few kilobytes
  var Zeros: TBytes;
  SetLength(Zeros, 1024 * 1024);
  var Bomb := ItemOf(TEncoding.UTF8.GetBytes('zeros'), Zeros, 8);
  WriteLn('bomb: ', Length(Bomb.Data), ' bytes for ', Bomb.Size);
  Zip := TZipFile.Create;
  WriteLn('defaults: ', Zip.MaxTotalSize, ' ', Zip.MaxFileCount);
  Zip.MaxTotalSize := Bomb.Size - 1;
  try
    Zip.Open(TBytesStream.Create(Archive([Bomb], [], False)), TZipMode.zmRead);
  except
    on E: EZipException do
      WriteLn(E.Message, ' (mode ', Ord(Zip.Mode), ')');
  end;
  Zip.MaxTotalSize := Bomb.Size;
  Zip.Open(TBytesStream.Create(Archive([Bomb], [], False)), TZipMode.zmRead);
  WriteLn('at the limit: ', Zip.FileCount);
  // The size of the central directory is the size read
  var Tiny := Bomb;
  Tiny.Size := 1000;
  Zip.Open(TBytesStream.Create(Archive([Tiny], [], False)), TZipMode.zmRead);
  try
    var Bytes: TBytes;
    Zip.Read(0, Bytes);
    WriteLn('unexpected success: ', Length(Bytes));
  except
    on E: EZipException do
      WriteLn('bomb with a small size: ', E.Message);
  end;
  Zip.MaxTotalSize := 100;
  Zip.MaxFileCount := 2;
  Zip.Open(TBytesStream.Create(Archive([Good, Good], [], False)), TZipMode.zmRead);
  WriteLn('two entries: ', Zip.FileCount, ' ', Zip.IndexOf('good.txt'));
  try
    Zip.Open(TBytesStream.Create(Archive([Good, Good, Good], [], False)), TZipMode.zmRead);
  except
    on E: EZipException do
      WriteLn(E.Message, ' (mode ', Ord(Zip.Mode), ')');
  end;
  try
    Zip.MaxTotalSize := 0;
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  try
    Zip.MaxFileCount := -1;
  except
    on E: EArgumentOutOfRangeException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  WriteLn('limits kept: ', Zip.MaxTotalSize, ' ', Zip.MaxFileCount);

  WriteLn('modes:');
  try
    Zip.Open(TBytesStream.Create(Valid), TZipMode.zmClosed);
  except
    on E: EZipException do
      WriteLn(Ord(TZipMode.zmClosed), ': ', E.Message);
  end;
  try
    Zip.Open(TStream(nil), TZipMode.zmRead);
  except
    on E: EArgumentException do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
  // Closed: the list and its comment as well
  try
    WriteLn('unexpected success: ', Zip.FileCount);
  except
    on E: EZipException do
      WriteLn('FileCount: ', E.Message);
  end;
  try
    WriteLn('unexpected success: ', Length(Zip.FileNames));
  except
    on E: EZipException do
      WriteLn('FileNames: ', E.Message);
  end;
  try
    WriteLn('unexpected success: ', Zip.Comment);
  except
    on E: EZipException do
      WriteLn('Comment: ', E.Message);
  end;
  try
    WriteLn('unexpected success: ', Zip.IndexOf('good.txt'));
  except
    on E: EZipException do
      WriteLn('IndexOf: ', E.Message);
  end;
  try
    var Infos := Zip.FileInfos;
    WriteLn('unexpected success: ', Length(Infos));
  except
    on E: EZipException do
      WriteLn('FileInfos: ', E.Message);
  end;
  try
    WriteLn(Zip.FileComment[0]);
  except
    on E: EZipException do
      WriteLn('FileComment: ', E.Message);
  end;
  Zip.Open(TBytesStream.Create(Valid), TZipMode.zmRead);
  try
    var Info := Zip.FileInfo[1];
    WriteLn('unexpected success: ', Info.Flag);
  except
    on E: EZipException do
      WriteLn('FileInfo[1]: ', E.Message);
  end;
  // Past the last entry, as before the first (XE4 raises EArgumentOutOfRangeException here)
  try
    var Bytes: TBytes;
    Zip.Read(1, Bytes);
    WriteLn('unexpected success: ', Length(Bytes));
  except
    on E: EZipException do
      WriteLn('Read(1): ', E.Message);
  end;
  try
    var Bytes: TBytes;
    Zip.Read('nothing', Bytes);
    WriteLn('unexpected success: ', Length(Bytes));
  except
    on E: EZipException do
      WriteLn('Read: ', E.Message);
  end;
  Zip.Free;
end.
