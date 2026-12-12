unit Puy.Xml;

interface

uses
  System.Classes,
  System.Generics.Collections,
  System.SysUtils,
  Xml.XMLIntf;

{$I Puy.Xml/TXmlConvert.Interface.inc}
{$I Puy.Xml/TXmlReader.Interface.inc}
{$I Puy.Xml/TXmlWriter.Interface.inc}

implementation

uses
  Puy.Serialization,
  System.Math,
  System.Rtti;

{$I Puy.Xml/XmlSyntax.Implementation.inc}
{$I Puy.Xml/TXmlConvert.Implementation.inc}
{$I Puy.Xml/TXmlReader.Implementation.inc}
{$I Puy.Xml/TXmlWriter.Implementation.inc}

end.
