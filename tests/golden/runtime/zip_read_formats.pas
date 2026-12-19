program ZipReadFormats;

// The forms of archives the reader takes (Zip64, data descriptors, the encodings of names and
// comments, an empty archive) and the streams of Read: they check the entry as it is read,
// seek forward only and stop once the archive is closed or read again.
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

procedure ShowAll(Zip: TZipFile);
begin
  WriteLn('count ', Zip.FileCount, ', comment "', Zip.Comment, '"');
  for var I := 0 to Zip.FileCount - 1 do
  begin
    var Info := Zip.FileInfo[I];
    var Bytes: TBytes;
    Zip.Read(I, Bytes);
    WriteLn('  ', Zip.FileNames[I], ' (', Length(Info.FileName), ' bytes) [', Zip.FileComment[I],
      '] flag=', Info.Flag, ' sizes=', IntToHex(Info.CompressedSize, 8), '/',
      IntToHex(Info.UncompressedSize, 8), ' offset=', IntToHex(Info.LocalHeaderOffset, 8),
      ': ', Text(Bytes));
  end;
end;

procedure Report(const Step: string; E: Exception);
begin
  WriteLn(Step, ': ', E.ClassName, ': ', E.Message);
end;

begin
  var Plain := Item('plain.txt', 'stored text');
  var Squeezed := Item('packed.txt', 'deflated text, deflated text, deflated text', 8);
  var Empty := Item('empty.txt', '', 8);

  WriteLn('Zip64:');
  var Zip := OpenBytes(Archive([Plain, Squeezed, Empty], TEncoding.UTF8.GetBytes('z64'), True));
  ShowAll(Zip);
  Zip.Free;

  WriteLn('data descriptors:');
  var WithSignature := Squeezed;
  WithSignature.Descriptor := True;
  WithSignature.DescriptorSignature := True;
  var NoSignature := Item('nosig.txt', 'no signature');
  NoSignature.Descriptor := True;
  Zip := OpenBytes(Archive([WithSignature, NoSignature], [], False));
  ShowAll(Zip);
  Zip.Free;
  Zip := OpenBytes(Archive([WithSignature, NoSignature], [], True));
  ShowAll(Zip);
  Zip.Free;
  var Wrong := WithSignature;
  Wrong.Crc := Wrong.Crc xor 1;
  var Data := Archive([Wrong], [], False);
  // Only the CRC-32 of the data descriptor is right
  var At := Length(Data) - 22 - 46 - Length(Wrong.Name) - 16 + 4;
  Data[At] := Data[At] xor 1;
  Zip := OpenBytes(Data);
  try
    var Bytes: TBytes;
    Zip.Read(0, Bytes);
    WriteLn('unexpected success: ', Length(Bytes));
  except
    on E: EZipException do
      Report('descriptor mismatch', E);
  end;
  Zip.Free;

  WriteLn('encodings:');
  var Marked := Item('日本語.txt', 'marked UTF-8');
  Marked.Flag := 2048;
  Marked.Comment := TEncoding.UTF8.GetBytes('コメント');
  var Unmarked := Item('naïve.txt', 'unmarked UTF-8');
  Unmarked.Comment := TEncoding.UTF8.GetBytes('ünmarked');
  // Not UTF-8: code page 437 ($81 is ü, $E1 is ß, $B0 is a shade)
  var OldName := ItemOf([$81, $E1, $B0, Ord('.'), Ord('t'), Ord('x'), Ord('t')],
    TEncoding.UTF8.GetBytes('code page 437'), 0);
  OldName.Comment := [$9C, Ord('1')];
  Zip := OpenBytes(Archive([Marked, Unmarked, OldName], [$84, $8E], False));
  ShowAll(Zip);
  WriteLn('IndexOf: ', Zip.IndexOf('日本語.txt'), ' ', Zip.IndexOf('NAÏVE.TXT'), ' ',
    Zip.IndexOf('naïve.TXT'), ' ', Zip.IndexOf('üß░.txt'));
  Zip.Free;
  var Bad := Item('bad', 'x');
  Bad.Name := [Ord('b'), $FF];
  Bad.Flag := 2048;
  try
    OpenBytes(Archive([Bad], [], False));
  except
    on E: EZipException do
      Report('marked name not UTF-8', E);
  end;
  Bad.Name := [Ord('b')];
  Bad.Comment := [$C3];
  try
    OpenBytes(Archive([Bad], [], False));
  except
    on E: EZipException do
      Report('marked comment not UTF-8', E);
  end;

  WriteLn('empty archive:');
  Zip := OpenBytes(Archive([], TEncoding.UTF8.GetBytes('nothing'), False));
  ShowAll(Zip);
  WriteLn('names ', Length(Zip.FileNames), ', infos ', Length(Zip.FileInfos), ', IndexOf ',
    Zip.IndexOf(''));
  Zip.Free;

  WriteLn('streams:');
  var Long := Item('long.txt', StringOfChar('a', 40000) + 'end', 8);
  var Raw := Item('raw.txt', '0123456789');
  var SmallItem := Item('small.txt', 'small deflated entry, small deflated entry', 8);
  Zip := OpenBytes(Archive([Long, Raw, SmallItem], [], False));
  var Stream: TStream;
  var Header: TZipHeader;
  Zip.Read('raw.txt', Stream, Header);
  WriteLn('stored: ', Stream is TZDecompressionStream, ', local name ', Text(Header.FileName),
    ', position ', Stream.Position);
  WriteLn('seek to ', Stream.Seek(4, TSeekOrigin.soBeginning));
  var Buffer: TBytes;
  SetLength(Buffer, 3);
  Stream.Read(Buffer, 0, 3);
  WriteLn('read ', Text(Buffer), ', position ', Stream.Position);
  try
    Stream.Seek(0, TSeekOrigin.soBeginning);
  except
    on E: EStreamError do
      Report('seek back', E);
  end;
  try
    Stream.Write(Buffer, 0, 1);
  except
    on E: EStreamError do
      Report('write', E);
  end;
  var Deflated: TStream;
  Zip.Read('long.txt', Deflated, Header);
  WriteLn('deflated: ', Deflated is TZDecompressionStream);
  WriteLn('seek to ', Deflated.Seek(39998, TSeekOrigin.soCurrent));
  SetLength(Buffer, 10);
  WriteLn('read ', Deflated.Read(Buffer, 0, 10), ', then ', Deflated.Read(Buffer, 0, 10));
  // The stored stream was made before the last Read
  try
    Stream.Read(Buffer, 0, 1);
  except
    on E: EZipException do
      Report('earlier stream', E);
  end;
  // Streams read to the end, and a deflated entry whose data the decoder has read ahead, stop
  // as well, on every read
  var Done: TStream;
  Zip.Read('raw.txt', Done, Header);
  SetLength(Buffer, 20);
  WriteLn('read to the end: ', Done.Read(Buffer, 0, 20), ', then ', Done.Read(Buffer, 0, 20));
  var SmallStream: TStream;
  Zip.Read('small.txt', SmallStream, Header);
  WriteLn('small: ', SmallStream.Read(Buffer, 0, 5));
  Zip.Close;
  for var Round := 1 to 2 do
  begin
    try
      Done.Read(Buffer, 0, 1);
    except
      on E: EZipException do
        Report('read to the end, after Close ' + IntToStr(Round), E);
    end;
    try
      SmallStream.Read(Buffer, 0, 5);
    except
      on E: EZipException do
        Report('deflated, after Close ' + IntToStr(Round), E);
    end;
  end;
  Zip.Free;
end.
