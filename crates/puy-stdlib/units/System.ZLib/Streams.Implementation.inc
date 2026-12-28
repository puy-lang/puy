const
  ZLibChunkSize = 32 * 1024;
  DeflateMethod = 8;
  UnexpectedEndText = 'unexpected end of compressed data';
  ChecksumMismatchText = 'compressed data checksum mismatch';

type
  TZLibFormat = TZCompressionStream.TFormat;

procedure ParseWindowBits(WindowBits: Integer; out Format: TZLibFormat; out Bits: Byte);
begin
  case WindowBits of
    8..15:
    begin
      Format := TZLibFormat.zfZlib;
      Bits := WindowBits;
    end;
    -15..-8:
    begin
      Format := TZLibFormat.zfRaw;
      Bits := -WindowBits;
    end;
    24..31:
    begin
      Format := TZLibFormat.zfGzip;
      Bits := WindowBits - 16;
    end;
  else
    raise EArgumentException.Create('invalid WindowBits');
  end;
end;

procedure PutWord32(var Buffer: TBytes; Offset: Integer; Value: Cardinal; LittleEndian: Boolean);
begin
  for var I := 0 to 3 do
  begin
    var Index := I;
    if not LittleEndian then
      Index := 3 - I;
    Buffer[Offset + Index] := Byte(Value shr (8 * I) and $FF);
  end;
end;

// Reads what PutWord32 writes.
function GetWord32(const Buffer: TBytes; Offset: Integer; LittleEndian: Boolean): Cardinal;
begin
  Result := 0;
  for var I := 0 to 3 do
  begin
    var Index := I;
    if not LittleEndian then
      Index := 3 - I;
    Result := Result or (Cardinal(Buffer[Offset + Index]) shl (8 * I));
  end;
end;

procedure UpdateTrailerState(
  Format: TZLibFormat;
  var Checksum, MemberSize: Cardinal;
  const Buffer: TBytes;
  Count: Integer
);
begin
  case Format of
    TZLibFormat.zfZlib:
      Checksum := UpdateAdler32(Checksum, Buffer, 0, Count);
    TZLibFormat.zfGzip:
    begin
      Checksum := UpdateCrc32(Checksum, Buffer, 0, Count);
      MemberSize := Cardinal((UInt64(MemberSize) + UInt64(Count)) and $FFFFFFFF);
    end;
  end;
end;

function ZLibHeader(Level: TZCompressionLevel; Bits: Byte): TBytes;
begin
  SetLength(Result, 2);
  Result[0] := (Bits - 8) shl 4 or DeflateMethod;
  var Flags := Ord(Level) shl 6;
  Result[1] := Flags + (31 - ((Integer(Result[0]) shl 8 or Flags) mod 31)) mod 31;
end;

function ZLibTrailer(Checksum: Cardinal): TBytes;
begin
  SetLength(Result, 4);
  PutWord32(Result, 0, Checksum, False);
end;

function ReadZLibTrailer(const Buffer: TBytes; Offset: Integer): Cardinal;
begin
  Result := GetWord32(Buffer, Offset, False);
end;

// Sets Bits to the window of the stream. Returns why the header is refused, or ''.
function CheckZLibHeader(Method, Flags, MaxBits: Byte; out Bits: Byte): string;
begin
  Bits := (Method shr 4) + 8;
  if ((Method and $F) <> DeflateMethod) or (Bits > MaxBits) or
      (((Integer(Method) shl 8 or Flags) mod 31) <> 0) then
    Exit('invalid zlib header');
  if (Flags and $20) <> 0 then
    Exit('zlib preset dictionaries are not supported');
  Result := '';
end;

{ TZCompressionStream }

constructor TZCompressionStream.Create(
  Level: TZCompressionLevel;
  Dest: TStream;
  WindowBits: Integer
);
begin
  inherited Create;
  Init(Level, Dest, WindowBits);
end;

constructor TZCompressionStream.Create(
  Dest: TStream;
  Level: TZCompressionLevel;
  WindowBits: Integer
);
begin
  inherited Create;
  Init(Level, Dest, WindowBits);
end;

constructor TZCompressionStream.Create(Dest: TStream);
begin
  inherited Create;
  Init(TZCompressionLevel.zcDefault, Dest, 15);
end;

procedure TZCompressionStream.Init(Level: TZCompressionLevel; Dest: TStream; WindowBits: Integer);
begin
  var Bits: Byte;
  ParseWindowBits(WindowBits, FFormat, Bits);
  if Dest = nil then
    raise EArgumentException.Create('the destination stream is nil');
  FFailed := True;
  FDest := Dest;
  FEncoder := TDeflateEncoder.Create(Bits, Ord(Level));
  SetLength(FBuffer, ZLibChunkSize);
  WriteHeader(Level, Bits);
  FFailed := False;
end;

destructor TZCompressionStream.Destroy;
begin
  try
    Close;
  finally
    inherited Destroy;
  end;
end;

procedure TZCompressionStream.WriteHeader(Level: TZCompressionLevel; Bits: Byte);
begin
  case FFormat of
    TZLibFormat.zfZlib:
    begin
      FChecksum := 1;
      var Header := ZLibHeader(Level, Bits);
      FDest.WriteBuffer(Header, Length(Header));
    end;
    TZLibFormat.zfGzip:
    begin
      var Header: TBytes := [$1F, $8B, DeflateMethod, 0, 0, 0, 0, 0, 0, 255];
      case Level of
        TZCompressionLevel.zcFastest: Header[8] := 4;
        TZCompressionLevel.zcMax: Header[8] := 2;
      end;
      FDest.WriteBuffer(Header, Length(Header));
    end;
  end;
end;

procedure TZCompressionStream.WriteBlock(FinalBlock: Boolean);
begin
  UpdateTrailerState(FFormat, FChecksum, FMemberSize, FBuffer, FUsed);
  var Compressed := FEncoder.EncodeBlock(FBuffer, FUsed, FinalBlock);
  // The encoder may keep all of it for a later block.
  if Length(Compressed) > 0 then
    FDest.WriteBuffer(Compressed, Length(Compressed));
  FUsed := 0;
end;

procedure TZCompressionStream.WriteTrailer;
begin
  var Trailer: TBytes;
  case FFormat of
    TZLibFormat.zfZlib:
      Trailer := ZLibTrailer(FChecksum);
    TZLibFormat.zfGzip:
    begin
      SetLength(Trailer, 8);
      PutWord32(Trailer, 0, FChecksum, True);
      PutWord32(Trailer, 4, FMemberSize, True);
    end;
  else
    Exit;
  end;
  FDest.WriteBuffer(Trailer, Length(Trailer));
end;

function TZCompressionStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TZCompressionStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FClosed or FFailed then
    raise EStreamError.Create('the stream is closed');
  raise EZCompressionError.Create('the compression stream is write-only');
end;

function TZCompressionStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if FClosed or FFailed then
    raise EStreamError.Create('the stream is closed');
  CheckBufferRange(Buffer, Offset, Count);
  FFailed := True;
  Result := Count;
  while Count > 0 do
  begin
    if FUsed = Length(FBuffer) then
      WriteBlock(False);
    var N := Length(FBuffer) - FUsed;
    if N > Count then
      N := Count;
    BytesCopy(FBuffer, FUsed, Buffer, Offset, N);
    Inc(FUsed, N);
    Inc(Offset, N);
    Dec(Count, N);
  end;
  FFailed := False;
end;

function TZCompressionStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  raise EStreamError.Create('the compression stream cannot seek');
end;

procedure TZCompressionStream.Close;
begin
  if FClosed then
    Exit;
  FClosed := True;
  try
    if (FEncoder <> nil) and not FFailed then
    begin
      WriteBlock(True);
      WriteTrailer;
    end;
  finally
    FEncoder := nil;
    FBuffer := nil;
    FDest := nil;
  end;
end;

{ TZDecompressionStream }

constructor TZDecompressionStream.Create(Source: TStream; WindowBits: Integer);
begin
  inherited Create;
  ParseWindowBits(WindowBits, FFormat, FWindowBits);
  if Source = nil then
    raise EArgumentException.Create('the source stream is nil');
  FSource := Source;
  SetLength(FInput, ZLibChunkSize);
end;

procedure TZDecompressionStream.Fail(const MessageText: string);
begin
  FFailure := MessageText;
  raise EZDecompressionError.Create(MessageText);
end;

procedure TZDecompressionStream.CheckOpen;
begin
  if FClosed then
    raise EStreamError.Create('the stream is closed');
  if FFailure <> '' then
    raise EZDecompressionError.Create(FFailure);
end;

function TZDecompressionStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TZDecompressionStream.Refill: Boolean;
begin
  var Available := FEnd - FOffset;
  if Available > 0 then
    BytesCopy(FInput, 0, FInput, FOffset, Available);
  FOffset := 0;
  FEnd := Available;
  var N := FSource.Read(FInput, FEnd, Length(FInput) - FEnd);
  Inc(FEnd, N);
  Result := N > 0;
end;

function TZDecompressionStream.NextByte: Byte;
begin
  if (FOffset = FEnd) and not Refill then
    Fail(UnexpectedEndText);
  Result := FInput[FOffset];
  Inc(FOffset);
end;

function TZDecompressionStream.ReadWord32(LittleEndian: Boolean): Cardinal;
begin
  var Bytes: TBytes;
  SetLength(Bytes, 4);
  for var I := 0 to 3 do
    Bytes[I] := NextByte;
  Result := GetWord32(Bytes, 0, LittleEndian);
end;

procedure TZDecompressionStream.SkipBytes(Count: Integer);
begin
  while Count > 0 do
  begin
    if (FOffset = FEnd) and not Refill then
      Fail(UnexpectedEndText);
    var N := FEnd - FOffset;
    if N > Count then
      N := Count;
    Inc(FOffset, N);
    Dec(Count, N);
  end;
end;

procedure TZDecompressionStream.SkipString;
begin
  repeat
    if NextByte = 0 then
      Exit;
  until False;
end;

procedure TZDecompressionStream.StartMember;
begin
  var Bits := FWindowBits;
  case FFormat of
    TZLibFormat.zfZlib:
    begin
      var Method := NextByte;
      var Flags := NextByte;
      var Failure := CheckZLibHeader(Method, Flags, FWindowBits, Bits);
      if Failure <> '' then
        Fail(Failure);
      FChecksum := 1;
    end;
    TZLibFormat.zfGzip:
    begin
      if (NextByte <> $1F) or (NextByte <> $8B) or (NextByte <> DeflateMethod) then
        Fail('invalid gzip header');
      var Flags := NextByte;
      if (Flags and $E0) <> 0 then
        Fail('invalid gzip header');
      SkipBytes(6);
      if (Flags and 4) <> 0 then
      begin
        var Extra := Integer(NextByte);
        Inc(Extra, Integer(NextByte) shl 8);
        SkipBytes(Extra);
      end;
      if (Flags and 8) <> 0 then
        SkipString;
      if (Flags and 16) <> 0 then
        SkipString;
      if (Flags and 2) <> 0 then
        SkipBytes(2);
      FChecksum := 0;
      FMemberSize := 0;
    end;
  end;
  FDecoder := TDeflateDecoder.Create(Bits);
end;

procedure TZDecompressionStream.FinishMember;
begin
  case FFormat of
    TZLibFormat.zfZlib:
      if ReadWord32(False) <> FChecksum then
        Fail(ChecksumMismatchText);
    TZLibFormat.zfGzip:
    begin
      if ReadWord32(True) <> FChecksum then
        Fail(ChecksumMismatchText);
      if ReadWord32(True) <> FMemberSize then
        Fail('gzip member size mismatch');
      FMemberComplete := True;
      FDecoder := nil;
      Exit;
    end;
  end;
  if (FOffset < FEnd) and FSource.CanSeek then
    FSource.Seek(Int64(FOffset) - FEnd, TSeekOrigin.soCurrent);
  FDone := True;
  FDecoder := nil;
end;

function TZDecompressionStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckOpen;
  CheckBufferRange(Buffer, Offset, Count);
  Result := 0;
  try
    while (Result < Count) and not FDone do
    begin
      if FDecoder = nil then
      begin
        // Only EOF after at least one complete gzip member is a clean end.
        if (FFormat = TZLibFormat.zfGzip) and (FOffset = FEnd) and not Refill then
        begin
          if FMemberComplete then
          begin
            FDone := True;
            Break;
          end;
          Fail(UnexpectedEndText);
        end;
        StartMember;
      end;

      var Limit := Count - Result;
      if Limit > ZLibChunkSize then
        Limit := ZLibChunkSize;
      var Chunk := FDecoder.DecodeChunk(FInput, FOffset, FEnd - FOffset, Limit);
      if Chunk.Failure <> '' then
        Fail(Chunk.Failure);
      Inc(FOffset, Chunk.Consumed);
      var N := Length(Chunk.Data);
      UpdateTrailerState(FFormat, FChecksum, FMemberSize, Chunk.Data, N);
      if Chunk.Finished then
        FinishMember;
      BytesCopy(Buffer, Offset + Result, Chunk.Data, 0, N);
      Inc(Result, N);
      Inc(FPosition, N);
      if not Chunk.Finished and (N < Limit) and not Refill then
        Fail(UnexpectedEndText);
    end;
  except
    if FFailure = '' then
      Close;
    raise;
  end;
end;

function TZDecompressionStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  CheckOpen;
  raise EZDecompressionError.Create('the decompression stream is read-only');
end;

function TZDecompressionStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  CheckOpen;
  var Target: Int64;
  case Origin of
    TSeekOrigin.soBeginning: Target := Offset;
    TSeekOrigin.soCurrent:
    begin
      if (Offset < 0) or (FPosition > High(Int64) - Offset) then
        raise EStreamError.Create('the decompression stream can only seek forward');
      Target := FPosition + Offset;
    end;
  else
    raise EStreamError.Create('the decompression stream can only seek forward');
  end;
  if Target < FPosition then
    raise EStreamError.Create('the decompression stream can only seek forward');
  if Target > FPosition then
  begin
    var Scratch: TBytes;
    SetLength(Scratch, ZLibChunkSize);
    while FPosition < Target do
    begin
      var N := Target - FPosition;
      if N > ZLibChunkSize then
        N := ZLibChunkSize;
      if Read(Scratch, Integer(N)) = 0 then
        Break;
    end;
  end;
  Result := FPosition;
end;

procedure TZDecompressionStream.Close;
begin
  FClosed := True;
  FDecoder := nil;
  FInput := nil;
  FSource := nil;
end;
