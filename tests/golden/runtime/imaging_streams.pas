program ImagingStreams;

// Reading from a stream, from its position to its end, and writing at its position
// (docs/spec/stdlib/Puy.Imaging/Files.md 1 and 3).

uses
  Puy.Imaging,
  System.Classes,
  System.SysUtils;

type
  // Cannot seek, and gives a few bytes at a time
  TDripStream = class(TBytesStream)
  protected
    function GetCanSeek: Boolean; override;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

  // States a length that no array can hold; reading from it would be a mistake
  THugeStream = class(TBytesStream)
  protected
    function GetSize: Int64; override;
  public
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function THugeStream.GetSize: Int64;
begin
  Result := 5000000000;
end;

function THugeStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Assert(False, 'nothing is read');
  Result := 0;
end;

function TDripStream.GetCanSeek: Boolean;
begin
  Result := False;
end;

function TDripStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  if Count > 1000 then
    Count := 1000;
  Result := inherited Read(Buffer, Offset, Count);
end;

// Noise, whose file is longer than the first buffer for a stream without a size
function Noise(Width, Height: Integer): TPixelImage;
begin
  Result := TPixelImage.Create(Width, Height);
  var P := Result.Pixels;
  var Value: Int64 := 1;
  for var I := 0 to High(P) do
  begin
    Value := Value * 48271 mod 2147483647;
    P[I] := Value shr 8 and 255;
  end;
end;

procedure Compare(const Name: string; const A, B: TPixelImage);
begin
  var Same := (A.Width = B.Width) and (Length(A.Pixels) = Length(B.Pixels));
  for var I := 0 to High(A.Pixels) do
    Same := Same and (A.Pixels[I] = B.Pixels[I]);
  WriteLn(Name, ': ', Same);
end;

begin
  var Img := Noise(150, 150);
  var S := TMemoryStream.Create;
  S.WriteBuffer([1, 2, 3], 3);
  Img.SaveToStream(S, TImageFormat.Png);
  WriteLn('at the end: ', S.Position = S.Size, ', long: ', S.Size > 65536);
  S.Position := 3;
  Compare('from the position', TPixelImage.LoadFromStream(S), Img);
  WriteLn('at the end: ', S.Position = S.Size);
  Compare('without seeking', TPixelImage.LoadFromStream(TDripStream.Create(Img.EncodePng)), Img);

  var Options := Default(TImageReadOptions);
  Options.Limits.MaxSide := 149;
  S.Position := 3;
  try
    TPixelImage.LoadFromStream(S, Options);
  except
    on E: EImageTooLargeError do
      WriteLn(E.Message);
  end;
  try
    TPixelImage.LoadFromStream(S);
  except
    on E: EImageError do
      WriteLn(E.Message);
  end;
  try
    TPixelImage.LoadFromStream(THugeStream.Create(nil));
  except
    on E: EOutOfMemory do
      WriteLn(E.Message);
  end;
  try
    Img.SaveToStream(S, TImageFormat.Unknown);
  except
    on E: EArgumentException do
      WriteLn(E.Message);
  end;
  try
    Default(TPixelImage).SaveToStream(S, TImageFormat.Png);
  except
    on E: EInvalidOperation do
      WriteLn(E.Message);
  end;
end.
