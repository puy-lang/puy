// puy-test: no-fs, clock=100
program XmlFileSystem;

// File methods work with the installed file system and write UTF-8 back to the loaded path.
uses Xml.XMLDoc, System.Classes, System.IOUtils, System.SysUtils, Puy.Testing;

begin
  TFileSystem.Install(TMemoryFileSystem.Create);
  try
    var Source := '<?xml version="1.0" encoding="UTF-16"?><item>été</item>';
    var Bytes := TEncoding.Unicode.GetPreamble + TEncoding.Unicode.GetBytes(Source);
    TFile.WriteAllBytes('item.xml', Bytes);
    var Doc := LoadXMLDocument('item.xml');
    WriteLn(Doc.Encoding, ' ', Doc.DocumentElement.Text);
    Doc.DocumentElement.Text := '日本語';
    Doc.SaveToFile;
    var Reader := TStreamReader.Create('item.xml');
    WriteLn(Reader.ReadToEnd);
  finally
    TFileSystem.Uninstall;
  end;
end.
