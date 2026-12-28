program ZLibBytes;

// ZCompress and ZDecompress do not go through the streams when the data is small, and must give
// the same bytes and the same errors as ZCompressStream and ZDecompressStream.
uses
  Puy.Random,
  System.Classes,
  System.SysUtils,
  System.ZLib;

const
  ChunkSize = 32768;

function SameBytes(const A, B: TBytes): Boolean;
begin
  if Length(A) <> Length(B) then
    Exit(False);
  for var I := 0 to High(A) do
    if A[I] <> B[I] then
      Exit(False);
  Result := True;
end;

function Unpack(const Data: TBytes; ByStream: Boolean; out Plain: TBytes): string;
begin
  Result := '';
  Plain := nil;
  try
    if ByStream then
    begin
      var Sink := TMemoryStream.Create;
      ZDecompressStream(TBytesStream.Create(Data), Sink);
      Plain := Sink.ToBytes;
    end
    else
      ZDecompress(Data, Plain);
  except
    on E: Exception do
      Result := E.ClassName + ': ' + E.Message;
  end;
end;

procedure CheckUnpack(const Name: string; const Data: TBytes; Report: Boolean = True);
begin
  var Direct, Streamed: TBytes;
  var DirectError := Unpack(Data, False, Direct);
  var StreamError := Unpack(Data, True, Streamed);
  if (DirectError <> StreamError) or not SameBytes(Direct, Streamed) then
    WriteLn(Name, ' differs: "', DirectError, '" and "', StreamError, '"');
  if not Report then
    Exit;
  if DirectError <> '' then
    WriteLn(Name, ': ', DirectError)
  else
    WriteLn(Name, ': ', Length(Direct), ' bytes');
end;

procedure CheckPack(const Name: string; const Plain: TBytes);
begin
  for var Level := TZCompressionLevel.zcNone to TZCompressionLevel.zcMax do
  begin
    var Direct, Back: TBytes;
    ZCompress(Plain, Direct, Level);
    var Sink := TMemoryStream.Create;
    ZCompressStream(TBytesStream.Create(Plain), Sink, Level);
    if not SameBytes(Direct, Sink.ToBytes) then
      WriteLn(Name, ' level ', Ord(Level), ': the compressed bytes differ');
    // The bytes after the stream are left alone.
    ZDecompress(Direct + [1, 2, 3], Back);
    if not SameBytes(Plain, Back) then
      WriteLn(Name, ' level ', Ord(Level), ': the data does not come back');
  end;
end;

function Repeated(const Part: TBytes; Size: Integer): TBytes;
begin
  SetLength(Result, Size);
  for var I := 0 to High(Result) do
    Result[I] := Part[I mod Length(Part)];
end;

begin
  // Sizes around the chunks of input and output, for data of long matches, of literals only and
  // of a skewed distribution.
  var Random := TRandom.Create(118);
  for var Size in [0, 1, 2, 300, 1024, 1025, ChunkSize - 1, ChunkSize, ChunkSize + 1, 100000] do
  begin
    var Noise, Skewed: TBytes;
    SetLength(Noise, Size);
    SetLength(Skewed, Size);
    for var I := 0 to Size - 1 do
    begin
      Noise[I] := Random.Next(256);
      Skewed[I] := Random.Next(1 + Random.Next(64));
    end;
    CheckPack('runs of ' + IntToStr(Size), Repeated([7], Size));
    CheckPack('noise of ' + IntToStr(Size), Noise);
    CheckPack('skewed of ' + IntToStr(Size), Skewed);
  end;
  WriteLn('packed');

  // Every cut and every damaged byte of a small stream.
  var Coded: TBytes;
  ZCompress(TEncoding.UTF8.GetBytes('the cat and the hat and the bat sat on the mat'), Coded);
  for var Cut := 0 to Length(Coded) do
    CheckUnpack('cut at ' + IntToStr(Cut), Copy(Coded, 0, Cut), Cut mod 16 = 0);
  for var I := 0 to High(Coded) do
  begin
    var Damaged := Copy(Coded);
    Damaged[I] := Damaged[I] xor $FF;
    CheckUnpack('damaged at ' + IntToStr(I), Damaged, (I < 2) or (I = High(Coded)));
  end;
  CheckUnpack('dictionary', [$78, $20]);

  // A chunk of input can hold no output at all: four empty blocks in every five bytes.
  var Blocks := Repeated([$02, $08, $20, $80, $00], 3 * ChunkSize div 5 * 5);
  CheckUnpack('empty blocks', [$78, $9C] + Blocks + [$03, $00, 0, 0, 0, 1]);
  CheckUnpack('empty blocks without an end', [$78, $9C] + Blocks);

  // Errors after the first chunk of input and of output: cuts around the end of the chunk and in
  // the trailer, and damage in the middle and in the checksum.
  var Noise: TBytes;
  SetLength(Noise, 40000);
  for var I := 0 to High(Noise) do
    Noise[I] := Random.Next(200);
  for var Plain in [Noise, Repeated([1, 2, 3], 100000)] do
  begin
    ZCompress(Plain, Coded);
    var Size := Length(Coded);
    for var Cut := ChunkSize - 8 to ChunkSize + 8 do
      if Cut < Size then
        CheckUnpack('cut at ' + IntToStr(Cut), Copy(Coded, 0, Cut), False);
    for var Missing := 1 to 6 do
      CheckUnpack('missing ' + IntToStr(Missing), Copy(Coded, 0, Size - Missing), Missing = 4);
    for var At in [Size div 2, Size - 1] do
    begin
      var Damaged := Copy(Coded);
      Damaged[At] := Damaged[At] xor $FF;
      CheckUnpack('damaged at ' + IntToStr(At), Damaged, At = Size - 1);
    end;
  end;

  // The trailer on both sides of the end of a chunk of input, after stored data.
  for var Size := ChunkSize - 16 to ChunkSize do
  begin
    ZCompress(Repeated([5, 6, 7], Size), Coded, TZCompressionLevel.zcNone);
    CheckUnpack('stored ' + IntToStr(Size), Coded, Size = ChunkSize);
  end;

  // A small window, and a header that promises a smaller window than the distances need.
  var Sink := TMemoryStream.Create;
  var Encoder := TZCompressionStream.Create(TZCompressionLevel.zcDefault, Sink, 9);
  Encoder.WriteBuffer(Noise, 1000);
  Encoder.WriteBuffer(Repeated([1, 2, 3], 1000), 1000);
  Encoder.Close;
  CheckUnpack('small window', Sink.ToBytes);
  ZCompress(Copy(Noise, 0, 1000) + Copy(Noise, 0, 1000), Coded);
  Coded[0] := $08;
  Coded[1] := $1D;
  CheckUnpack('distance outside the window', Coded);

  // The same variable on both sides.
  ZCompress(Repeated([1, 2], 10), Coded);
  var Both := Copy(Coded);
  ZDecompress(Both, Both);
  WriteLn(Length(Both));
end.
