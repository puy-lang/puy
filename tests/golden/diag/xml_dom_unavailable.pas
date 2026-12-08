program XmlDomUnavailable;

// Known component and DOM vendor APIs are reported as unavailable.
uses Xml.XMLDoc;

begin
  var Doc := TXMLDocument.Create;
  Doc.Active := True;
  WriteLn(Doc.Owner);
  WriteLn(Doc.DOMVendor);
end.
