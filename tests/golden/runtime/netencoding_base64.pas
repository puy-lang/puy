program NetEncodingBase64;

// RFC 4648 vectors, wrapping, and byte and stream overloads of System.NetEncoding.
uses
  System.Classes, System.NetEncoding, System.SysUtils;

type
  TShortStream = class(TStringStream)
  public
    LimitWrites: Boolean;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TShortStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count > 2 then
    Count := 2;
  Result := inherited Read(Buffer, Offset, Count);
end;

function TShortStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if LimitWrites and (Count > 2) then
    Count := 2;
  Result := inherited Write(Buffer, Offset, Count);
end;

procedure ShowVector(const Input: string);
begin
  var Encoded := TNetEncoding.Base64.Encode(Input);
  WriteLn('[', Encoded, '] [', TNetEncoding.Base64.Decode(Encoded), ']');
end;

procedure ShowError(const Input: string);
begin
  try
    WriteLn(TNetEncoding.Base64.Decode(Input));
  except
    on E: EEncodingError do
      WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  ShowVector('');
  ShowVector('f');
  ShowVector('fo');
  ShowVector('foo');
  ShowVector('foob');
  ShowVector('fooba');
  ShowVector('foobar');
  WriteLn(TNetEncoding.Base64 = TNetEncoding.Base64, ' ',
    TNetEncoding.Base64URL = TNetEncoding.Base64URL);

  var Mime := TBase64Encoding.Create(76);
  try
    var Text := StringOfChar('a', 58);
    var Encoded := Mime.Encode(Text);
    WriteLn(Length(Encoded), ' ', Ord(Encoded[77]), ' ', Ord(Encoded[78]), ' ',
      Copy(Encoded, 79, 4), ' ', Mime.Decode(Encoded) = Text);
    WriteLn(Length(Mime.Encode(StringOfChar('a', 57))));
  finally
    Mime.Free;
  end;
  var Wrapped := TBase64Encoding.Create(3, '|');
  try
    WriteLn(Wrapped.Encode('foob'));
  finally
    Wrapped.Free;
  end;
  var Unwrapped := TBase64Encoding.Create(-1, '|');
  try
    WriteLn(Unwrapped.Encode('foob'));
  finally
    Unwrapped.Free;
  end;

  var Raw: TBytes := [$FB, $FF];
  WriteLn(TNetEncoding.Base64.EncodeBytesToString(Raw), ' ',
    TNetEncoding.Base64URL.EncodeBytesToString(Raw));
  var RawUnpadded := TNetEncoding.Base64URL.DecodeStringToBytes('-_8');
  var RawPadded := TNetEncoding.Base64URL.DecodeStringToBytes('-_8=');
  WriteLn(RawUnpadded[0], ' ', RawUnpadded[1], ' ', RawPadded[0], ' ', RawPadded[1]);

  WriteLn(TNetEncoding.Base64.Decode(' Z' + #13#10 + 'g= = '));
  WriteLn(TNetEncoding.Base64.Decode('Zh=='), ' ', TNetEncoding.Base64.Decode('Zm9='));
  ShowError('Zm?=');
  ShowError('Zg== A');
  ShowError('Z' + #10);
  ShowError('Zg=');
  ShowError('Zg');

  var EncodedBytes := TNetEncoding.Base64.Encode(Raw);
  var DecodedBytes := TNetEncoding.Base64.Decode(EncodedBytes);
  WriteLn(EncodedBytes[0], ' ', EncodedBytes[3], ' ', DecodedBytes[0], ' ', DecodedBytes[1]);
  WriteLn(TNetEncoding.Base64.Decode('/w==') = #$FFFD);

  var Source := TShortStream.Create('!foobar');
  var Destination := TShortStream.Create('>');
  Destination.LimitWrites := True;
  Source.Position := 1;
  Destination.Position := 1;
  WriteLn(TNetEncoding.Base64.Encode(Source, Destination), ' ', Source.Position, ' ',
    Destination.Position, ' ', Destination.DataString);
  Destination.Position := 1;
  var Decoded := TStringStream.Create;
  WriteLn(TNetEncoding.Base64.Decode(Destination, Decoded), ' ', Decoded.DataString);
  WriteLn(TNetEncoding.Base64.Decode(Destination, Decoded), ' ', Decoded.Position);
end.
