function TPixelImage.EncodePng(Compression: TPngCompression): TBytes;
begin
  CheckNotEmpty('EncodePng');
  CheckMemory(PngEncodeMemory(FWidth, FHeight));
  Result := EncodePngPixels(FPixels, FWidth, Ord(Compression) + 1);
end;
