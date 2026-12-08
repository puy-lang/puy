unit Puy.Xml;

interface

uses
  System.SysUtils, System.Classes, System.Generics.Collections, Xml.XMLIntf;

{$I Puy.Xml/TXmlConvert.Interface.inc}
{$I Puy.Xml/TXmlReader.Interface.inc}
{$I Puy.Xml/TXmlWriter.Interface.inc}

implementation

uses
  System.Math, System.Rtti, Puy.Serialization;

{$I Puy.Xml/XmlSyntax.Implementation.inc}
{$I Puy.Xml/TXmlConvert.Implementation.inc}
{$I Puy.Xml/TXmlReader.Implementation.inc}
{$I Puy.Xml/TXmlWriter.Implementation.inc}

end.
