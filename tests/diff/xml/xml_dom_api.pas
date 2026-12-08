program XmlDomApi;

// Use the common signatures and inspect XML without relying on formatting by the DOM vendor.
uses
  {$IFNDEF PUY}
  Winapi.ActiveX, Xml.xmldom,
  {$ENDIF}
  Xml.XMLIntf, Xml.XMLDoc;

procedure Exercise;
var
  Doc: IXMLDocument;
  Root, Child: IXMLNode;
  XML: DOMString;
begin
  Doc := LoadXMLData('<root><entry>old</entry></root>');
  Root := Doc.DocumentElement;
  Child := Root.ChildNodes['entry'];
  WriteLn(Child.Text);
  Child.Text := 'new';
  Child.Attributes['name'] := 'Puy';
  Child.Attributes['n'] := 42;
  WriteLn(Ord(Child.HasAttribute('name')), ' ', Ord(Child.HasAttribute('n')));
  XML := '';
  Doc.SaveToXML(XML);
  WriteLn(Ord(Pos('name="Puy"', string(XML)) > 0), ' ', Ord(Pos('n="42"', string(XML)) > 0), ' ',
    Ord(Pos('>new</entry>', string(XML)) > 0));
end;

begin
  {$IFNDEF PUY}
  CoInitialize(nil);
  try
  {$ENDIF}
    Exercise;
  {$IFNDEF PUY}
  finally
    CoUninitialize;
  end;
  {$ENDIF}
end.
