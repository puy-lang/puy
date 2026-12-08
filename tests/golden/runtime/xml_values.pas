program XmlValues;

// Keep assigned TValue types and empty nodes, and read XML lexical values explicitly.
uses Xml.XMLIntf, Xml.XMLDoc, Puy.Xml, System.SysUtils, System.Math;

type
  TColor = (Red, Blue);

begin
  var Doc := LoadXMLData('<root a=""><pair></pair><short/></root>');
  var Root := Doc.DocumentElement;
  Root.Attributes['n'] := 17;
  Root.Attributes['ok'] := True;
  Root.Attributes['decimal'] := 1.25;
  Root.Attributes['pos'] := Infinity;
  Root.Attributes['neg'] := NegInfinity;
  Root.Attributes['nan'] := NaN;
  Root.Attributes['empty'] := TValue.Empty;
  Root.Attributes['date'] := TValue.From<TDate>(TDate(1));
  Root.Attributes['time'] := TValue.From<TTime>(TTime(0.5));
  Root.Attributes['color'] := TValue.From<TColor>(TColor.Blue);
  Root.Attributes['money'] := Currency(123.4567);
  WriteLn(Root.Attributes['n'].IsType<Integer>, ' ', Root.Attributes['ok'].IsType<Boolean>, ' ',
    Root.Attributes['decimal'].IsType<Double>);
  WriteLn(Root.Attributes['missing'].IsEmpty, ' ', Root.Attributes['empty'].IsType<string>);
  var Pair := Root.ChildNodes['pair'];
  var ShortNode := Root.ChildNodes['short'];
  WriteLn('children: ', Pair.ChildNodes.Count, ' ', ShortNode.ChildNodes.Count);
  var S := '';
  Doc.SaveToXML(S);
  WriteLn(S);
  var Roundtrip := LoadXMLData(S).DocumentElement;
  WriteLn(Roundtrip.Attributes['n'].IsType<string>, ' ',
    TXmlConvert.AsType<Integer>(Roundtrip.Attributes['n']));
  WriteLn(TXmlConvert.AsType<Boolean>(#9'1 '), ' ', TXmlConvert.AsType<Boolean>('0'), ' ',
    TXmlConvert.AsType<Double>(' -1.25e2 '));
  WriteLn(TXmlConvert.AsType<UInt64>('18446744073709551615'), ' ',
    TXmlConvert.AsType<Currency>('-922337203685477.5808'));
  WriteLn(TXmlConvert.ToXmlString(TValue.From<TDateTime>(
    TXmlConvert.AsType<TDateTime>('2026-11-01T12:04:05.123'))));
  WriteLn('special: ', IsInfinite(TXmlConvert.AsType<Double>('INF')), ' ',
    IsNan(TXmlConvert.AsType<Single>('NaN')));
  var Small: Byte := 12;
  WriteLn(TXmlConvert.TryAsType<Byte>('256', Small), ' ', Small);
  WriteLn(TXmlConvert.TryAsType<Byte>('$1a', Small), ' ', Small);
  WriteLn(TXmlConvert.TryAsType<Byte>(TValue.Empty, Small), ' ', Small);
  WriteLn('empty string: [', TXmlConvert.AsType<string>(TValue.Empty), ']');
  try
    WriteLn(TXmlConvert.AsType<Boolean>('True'));
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
  try
    Root.NodeValue := 'replacement';
  except
    on E: EXMLDocError do WriteLn(E.Message);
  end;
  Pair.NodeValue := 13;
  WriteLn(Pair.NodeValue.IsType<Integer>, ' ', Pair.Text, ' ', Pair.ChildNodes.Count);
  Pair.NodeValue := TValue.Empty;
  WriteLn(Pair.XML, ' ', Pair.ChildNodes.Count, ' ', Pair.NodeValue.IsType<string>);
  Root.AttributeNodes.Delete('a');
  WriteLn(Root.HasAttribute('a'), ' ', Root.Attributes['a'].IsEmpty);
end.
