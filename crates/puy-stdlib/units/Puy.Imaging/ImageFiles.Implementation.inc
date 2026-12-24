// The formats in common: telling them apart, ReadInfo, Decode, files and streams. A format takes
// part with a function for the header and one for the pixels (TImageHeader and TDecodedPixels of
// Puy.Imaging.Native), and with one that encodes an image with the default options.

const
  DefaultMaxSide = 32768;
  DefaultMaxPixels = 50000000;

function StartsWith(const Data, Start: TBytes): Boolean;
begin
  if Length(Data) < Length(Start) then
    Exit(False);
  for var I := 0 to High(Start) do
    if Data[I] <> Start[I] then
      Exit(False);
  Result := True;
end;

function FormatOfData(const Data: TBytes): TImageFormat;
begin
  if StartsWith(Data, [$89, $50, $4E, $47, $0D, $0A, $1A, $0A]) then
    Result := TImageFormat.Png
  else if StartsWith(Data, [$FF, $D8, $FF]) then
    Result := TImageFormat.Jpeg
  else
    Result := TImageFormat.Unknown;
end;

// The format of a file to write; Unknown if there is none for the extension
function FormatOfFileName(const FileName: string): TImageFormat;
begin
  var Extension := LowerCase(ExtractFileExt(FileName));
  if Extension = '.png' then
    Result := TImageFormat.Png
  else if (Extension = '.jpg') or (Extension = '.jpeg') then
    Result := TImageFormat.Jpeg
  else
    Result := TImageFormat.Unknown;
end;

// Raises if Failure, the reason a reader gives, is not empty
procedure CheckData(const Method: string; Format: TImageFormat; const Failure: string);
begin
  if Failure = '' then
    Exit;
  var Name := 'PNG';
  if Format = TImageFormat.Jpeg then
    Name := 'JPEG';
  raise EImageError.CreateFmt('TPixelImage.%s: invalid %s: %s', [Method, Name, Failure]);
end;

function ReadHeader(
  const Method: string;
  const Data: TBytes;
  out Format: TImageFormat
): TImageHeader;
begin
  Format := FormatOfData(Data);
  case Format of
    TImageFormat.Png: Result := ReadPngHeader(Data);
    TImageFormat.Jpeg: Result := ReadJpegHeader(Data);
  else
    raise EImageError.CreateFmt(
      'TPixelImage.%s: the data is not in a known image format',
      [Method]
    );
  end;
  CheckData(Method, Format, Result.Failure);
end;

// The limits with the defaults in the place of 0
function CheckedLimits(const Method: string; const Limits: TImageLimits): TImageLimits;
begin
  if (Limits.MaxSide < 0) or (Limits.MaxPixels < 0) then
    raise EArgumentOutOfRangeException.CreateFmt(
      'TPixelImage.%s: the limits (%d a side, %d pixels) are negative',
      [Method, Limits.MaxSide, Limits.MaxPixels]
    );
  Result := Limits;
  if Result.MaxSide = 0 then
    Result.MaxSide := DefaultMaxSide;
  if Result.MaxPixels = 0 then
    Result.MaxPixels := DefaultMaxPixels;
end;

procedure CheckLimits(
  const Method: string;
  Width, Height: Integer;
  const Limits: TImageLimits
);
begin
  var Count := Int64(Width) * Height;
  if (Width > Limits.MaxSide) or (Height > Limits.MaxSide) or (Count > Limits.MaxPixels) then
    raise EImageTooLargeError.CreateFmt(
      'TPixelImage.%s: the image of %d x %d is over the limits (%d a side, %d pixels)',
      [Method, Width, Height, Limits.MaxSide, Limits.MaxPixels]
    );
  // Limits of the caller may be larger than what an image can hold
  if Count > MaxInt div PixelSize then
    raise EImageTooLargeError.CreateFmt(
      'TPixelImage.%s: the pixels of %d x %d do not fit in one TBytes',
      [Method, Width, Height]
    );
end;

function DecodeData(
  const Method: string;
  const Data: TBytes;
  const Options: TImageReadOptions
): TPixelImage;
begin
  var Limits := CheckedLimits(Method, Options.Limits);
  var Format: TImageFormat;
  var Header := ReadHeader(Method, Data, Format);
  CheckLimits(Method, Header.Width, Header.Height, Limits);
  CheckData(Method, Format, Header.Refusal);

  var Turned := (Header.Orientation <> 1) and not Options.KeepOrientation;
  var Memory := Header.Memory;
  // The pixels as stored and as turned
  var Both := Int64(Header.Width) * Header.Height * PixelSize * 2;
  if Turned and (Memory < Both) then
    Memory := Both;
  CheckMemory(Memory);

  var Decoded: TDecodedPixels;
  if Format = TImageFormat.Png then
    Decoded := DecodePngPixels(Data)
  else
    Decoded := DecodeJpegPixels(Data);
  CheckData(Method, Format, Decoded.Failure);
  if not Turned then
    Exit(TPixelImage.FromPixels(Header.Width, Header.Height, Decoded.Pixels));
  var Pixels := OrientPixels(Decoded.Pixels, Header.Width, Header.Orientation);
  if Header.Orientation >= 5 then
    Result := TPixelImage.FromPixels(Header.Height, Header.Width, Pixels)
  else
    Result := TPixelImage.FromPixels(Header.Width, Header.Height, Pixels);
end;

// The bytes from the position of the stream to its end
function ReadRest(Stream: TStream): TBytes;
const
  FirstSize = 64 * 1024;
  TooLong = 'the stream has more bytes than fit in one TBytes';
begin
  // One byte more than what is left finds the end without growing the array
  var Size: Int64 := 0;
  if Stream.CanSeek then
    Size := Stream.Size - Stream.Position + 1;
  if Size > Int64(MaxInt) + 1 then
    raise EOutOfMemory.Create(TooLong);
  if Size < FirstSize then
    Size := FirstSize;
  if Size > MaxInt then
    Size := MaxInt;
  SetLength(Result, Size);
  var Total := 0;
  while True do
  begin
    var Count := Stream.Read(Result, Total, Length(Result) - Total);
    if Count = 0 then
      Break;
    Inc(Total, Count);
    if Total = Length(Result) then
    begin
      if Total = MaxInt then
      begin
        var Next: TBytes := [0];
        if Stream.Read(Next, 0, 1) = 0 then
          Break;
        raise EOutOfMemory.Create(TooLong);
      end;
      Size := Int64(Total) * 2;
      if Size > MaxInt then
        Size := MaxInt;
      SetLength(Result, Size);
    end;
  end;
  SetLength(Result, Total);
end;

function EncodeAs(const Image: TPixelImage; Format: TImageFormat): TBytes;
begin
  if Format = TImageFormat.Png then
    Result := Image.EncodePng
  else
    Result := EncodeDefaultJpeg(Image);
end;

class function TPixelImage.ReadInfo(const Data: TBytes): TImageInfo;
begin
  Result := Default(TImageInfo);
  var Header := ReadHeader('ReadInfo', Data, Result.Format);
  Result.Width := Header.Width;
  Result.Height := Header.Height;
  Result.Orientation := Header.Orientation;
end;

class function TPixelImage.Decode(const Data: TBytes): TPixelImage;
begin
  Result := DecodeData('Decode', Data, Default(TImageReadOptions));
end;

class function TPixelImage.Decode(
  const Data: TBytes;
  const Options: TImageReadOptions
): TPixelImage;
begin
  Result := DecodeData('Decode', Data, Options);
end;

class function TPixelImage.LoadFromFile(const FileName: string): TPixelImage;
begin
  Result := LoadFromFile(FileName, Default(TImageReadOptions));
end;

class function TPixelImage.LoadFromFile(
  const FileName: string;
  const Options: TImageReadOptions
): TPixelImage;
begin
  Result := DecodeData('LoadFromFile', TFile.ReadAllBytes(FileName), Options);
end;

class function TPixelImage.LoadFromStream(Stream: TStream): TPixelImage;
begin
  Result := LoadFromStream(Stream, Default(TImageReadOptions));
end;

class function TPixelImage.LoadFromStream(
  Stream: TStream;
  const Options: TImageReadOptions
): TPixelImage;
begin
  Result := DecodeData('LoadFromStream', ReadRest(Stream), Options);
end;

procedure TPixelImage.SaveToFile(const FileName: string);
begin
  var Format := FormatOfFileName(FileName);
  if Format = TImageFormat.Unknown then
    raise EArgumentException.CreateFmt(
      'TPixelImage.SaveToFile: no image format has the extension of ''%s''',
      [FileName]
    );
  CheckNotEmpty('SaveToFile');
  TFile.WriteAllBytes(FileName, EncodeAs(Self, Format));
end;

procedure TPixelImage.SaveToStream(Stream: TStream; Format: TImageFormat);
begin
  if Format = TImageFormat.Unknown then
    raise EArgumentException.Create('TPixelImage.SaveToStream: the format is Unknown');
  CheckNotEmpty('SaveToStream');
  var Data := EncodeAs(Self, Format);
  Stream.WriteBuffer(Data, Length(Data));
end;
