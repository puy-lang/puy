program ZipCopyFrom;

// The streams of the entries of a zip file cannot seek freely, stored or compressed: CopyFrom
// without a count copies the content from the position to the end.

uses
  System.SysUtils, System.Classes, System.Zip;

begin
  var Archive := TMemoryStream.Create;
  var Zip := TZipFile.Create;
  try
    Zip.Open(Archive, TZipMode.zmWrite);
    Zip.Add(TEncoding.UTF8.GetBytes('stored text'), 'a', TZipCompression.zcStored);
    Zip.Add(TEncoding.UTF8.GetBytes('packed text'), 'b', TZipCompression.zcDeflate);
    Zip.Close;

    Archive.Position := 0;
    Zip.Open(Archive, TZipMode.zmRead);
    for var Name in ['a', 'b'] do
    begin
      var Entry: TStream;
      var Header: TZipHeader;
      Zip.Read(Name, Entry, Header);
      Entry.Position := 3;
      var Text := TStringStream.Create;
      WriteLn(Header.CompressionMethod, ' ', Entry.CanSeek, ' ', Text.CopyFrom(Entry), ' ', Text.DataString);
    end;
    Zip.Close;
  finally
    Zip.Free;
  end;
end.
