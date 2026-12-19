program ZipUnavailable;

// System.Zip lists the compression handlers of other methods as not provided (E3022), through
// the class and through an instance.
uses System.Zip;

begin
  TZipFile.RegisterCompressionHandler(TZipCompression.zcBZIP2, nil, nil);
  var Zip := TZipFile.Create;
  Zip.RegisterCompressionHandler(TZipCompression.zcLZMA, nil, nil);
end.
