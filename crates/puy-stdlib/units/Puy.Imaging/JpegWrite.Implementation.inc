// Writing JPEG (M7-59). ImageFiles calls this to save a JPEG with the default options

function EncodeDefaultJpeg(const Image: TPixelImage): TBytes;
begin
  raise ENotSupportedException.Create('writing JPEG is not supported yet');
end;
