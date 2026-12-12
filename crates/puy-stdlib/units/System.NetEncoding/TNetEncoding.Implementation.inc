class function TNetEncoding.GetBase64: TNetEncoding;
begin
  if FBase64 = nil then
    FBase64 := TBase64Encoding.Create;
  Result := FBase64;
end;

class function TNetEncoding.GetBase64URL: TNetEncoding;
begin
  if FBase64URL = nil then
    FBase64URL := TBase64URLEncoding.Create;
  Result := FBase64URL;
end;

class function TNetEncoding.GetURL: TNetEncoding;
begin
  if FURL = nil then
    FURL := TURLEncoding.Create;
  Result := FURL;
end;

class function TNetEncoding.GetHTML: TNetEncoding;
begin
  if FHTML = nil then
    FHTML := THTMLEncoding.Create;
  Result := FHTML;
end;

class procedure TNetEncoding.FreeStandard;
begin
  FreeAndNil(FBase64);
  FreeAndNil(FBase64URL);
  FreeAndNil(FURL);
  FreeAndNil(FHTML);
end;

function TNetEncoding.Encode(const Input: string): string;
begin
  Result := EncodeBytesToString(TEncoding.UTF8.GetBytes(Input));
end;

function TNetEncoding.Decode(const Input: string): string;
begin
  Result := TEncoding.UTF8.GetString(DecodeStringToBytes(Input));
end;

function TNetEncoding.EncodeBytesToString(const Input: TBytes): string;
begin
  Result := TEncoding.UTF8.GetString(EncodeBytes(Input));
end;

function TNetEncoding.DecodeStringToBytes(const Input: string): TBytes;
begin
  Result := DecodeBytes(TEncoding.UTF8.GetBytes(Input));
end;

function TNetEncoding.Encode(const Input: TBytes): TBytes;
begin
  Result := EncodeBytes(Input);
end;

function TNetEncoding.Decode(const Input: TBytes): TBytes;
begin
  Result := DecodeBytes(Input);
end;

function ReadStreamBytes(Input: TStream): TBytes;
begin
  var Buffer: TBytes;
  SetLength(Buffer, 8192);
  var Staging := TMemoryStream.Create;
  while True do
  begin
    var Count := Input.Read(Buffer, Length(Buffer));
    if Count = 0 then
      Break;
    Staging.WriteBuffer(Buffer, Count);
  end;
  Result := Staging.ToBytes;
end;

function WriteStreamBytes(Output: TStream; const Bytes: TBytes): Integer;
begin
  Result := 0;
  while Result < Length(Bytes) do
  begin
    var Count := Output.Write(Bytes, Result, Length(Bytes) - Result);
    if Count = 0 then
      raise EWriteError.Create(
        'the stream stopped after ' + IntToStr(Result) + ' of ' +
            IntToStr(Length(Bytes)) + ' bytes'
      );
    Inc(Result, Count);
  end;
end;

function TNetEncoding.Encode(Input, Output: TStream): Integer;
begin
  Result := WriteStreamBytes(Output, EncodeBytes(ReadStreamBytes(Input)));
end;

function TNetEncoding.Decode(Input, Output: TStream): Integer;
begin
  Result := WriteStreamBytes(Output, DecodeBytes(ReadStreamBytes(Input)));
end;

// The hexadecimal digit shared by percent escapes and hexadecimal HTML entities.
function HexDigit(Value: Byte): Integer;
begin
  case Value of
    $30..$39: Result := Value - $30;
    $41..$46: Result := Value - $41 + 10;
    $61..$66: Result := Value - $61 + 10;
  else
    Result := -1;
  end;
end;
