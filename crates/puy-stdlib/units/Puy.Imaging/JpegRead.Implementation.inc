// Reading JPEG (M7-58). ImageFiles calls these two for a file that starts as a JPEG

const
  JpegReadingFailure = 'reading JPEG is not supported yet';

function ReadJpegHeader(const Data: TBytes): TImageHeader;
begin
  Result := Default(TImageHeader);
  Result.Failure := JpegReadingFailure;
end;

function DecodeJpegPixels(const Data: TBytes): TDecodedPixels;
begin
  Result := Default(TDecodedPixels);
  Result.Failure := JpegReadingFailure;
end;
