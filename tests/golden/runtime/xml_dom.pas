program XmlDom;

// Keep DOM order and expanded names, and exercise list mutations and weak ownership.
uses Xml.XMLIntf, Xml.XMLDoc, System.Classes, System.SysUtils;

function HeldChild: IXMLNode;
begin
  var Doc := LoadXMLData('<root><child>alive</child></root>');
  Result := Doc.DocumentElement.ChildNodes['child'];
end;

begin
  var Doc := LoadXMLData('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>' +
    '<?setup test?><a xmlns="urn:default" xmlns:p="urn:p" p:id="3" id="4">' +
    'before<![CDATA[<inside>]]><!--note--><p:b><c xmlns=""/></p:b>after</a><!--end-->');
  var Root := Doc.DocumentElement;
  WriteLn(Doc.Version, ' ', Doc.Encoding, ' ', Doc.StandAlone, ' ', Doc.ChildNodes.Count);
  WriteLn(Root.NodeName, ' ', Root.NamespaceURI, ' ', Root.OwnerDocument = Doc);
  for var I := 0 to Root.AttributeNodes.Count - 1 do
  begin
    var Attr := Root.AttributeNodes[I];
    WriteLn(Attr.NodeName, ' ', Attr.LocalName, ' [', Attr.NamespaceURI, '] ', Attr.Text);
  end;
  for var I := 0 to Root.ChildNodes.Count - 1 do
  begin
    var Child := Root.ChildNodes[I];
    WriteLn(Child.NodeType, ' ', Child.NodeName, ' [', Child.Text, ']');
  end;
  var B := Root.ChildNodes.FindNode('b', 'urn:p');
  WriteLn(B = Root.ChildNodes.Nodes['p:b'], ' ', B.ParentNode = Root);
  WriteLn('namespace reset: [', B.ChildNodes[0].NamespaceURI, ']');
  B.SetAttributeNS('other', 'urn:p', 'reuse');
  var Leaf := B.AddChild('leaf', 'urn:p', True);
  WriteLn('reused prefix: ', B.AttributeNodes.First.NodeName, ' ', Leaf.NodeName);
  var C := B.ChildNodes[0];
  C.Attributes['xmlns:p'] := 'urn:shadow';
  C.SetAttributeNS('new', 'urn:p', 'value');
  WriteLn('shadowed prefix: ', C.AttributeNodes.Last.NodeName);
  WriteLn('missing: ', Root.ChildNodes.FindNode('missing') = nil);
  try
    WriteLn(Root.ChildNodes['missing'].NameSpaceURI);
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
  try
    WriteLn(Root.ChildNodes[99].NodeName);
  except
    on E: ERangeError do WriteLn(E.Message);
  end;
  WriteLn(Doc.ChildNodes.First.XML, ' ', Doc.ChildNodes.Last.XML);

  var Built := NewXMLDocument;
  Root := Built.AddChild('root', 'urn:root');
  Root.SetAttributeNS('id', 'urn:id', 42);
  Root.SetAttributeNS('other', 'urn:other', 'x');
  Root.AddChild('last').Text := 'value';
  var First := Root.AddChild('first', 0);
  var Look := Root.ChildNodes;
  WriteLn(Look.IndexOf(First), ' ', Look.Remove(First), ' ', First.ParentNode = nil);
  Look.Insert(0, First);
  var Nested := First.AddChild('nested');
  Look.Add(Nested);
  WriteLn(First.HasChildNodes, ' ', Look.Last.ParentNode = Root);
  try
    Nested.ChildNodes.Add(Root);
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
  try
    Look.Add(Doc.DocumentElement);
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
  Built.Options := [TXMLDocOption.doNodeAutoIndent];
  var S := '';
  Built.SaveToXML(S);
  WriteLn(S);

  var Stream := TMemoryStream.Create;
  Built.SaveToStream(Stream);
  Stream.Position := 0;
  var Reloaded := TXMLDocument.Create;
  Reloaded.LoadFromStream(Stream);
  WriteLn(Reloaded.DocumentElement.HasAttribute('id', 'urn:id'), ' ',
    Reloaded.DocumentElement.ChildNodes['last'].Text);
  try
    Reloaded.LoadFromXML('<broken>');
  except
    on E: EXMLDocError do WriteLn('still ', Reloaded.DocumentElement.NodeName);
  end;

  var Kept := HeldChild;
  WriteLn(Kept.Text, ' ', Kept.ParentNode = nil, ' ', Kept.OwnerDocument = nil);
end.
