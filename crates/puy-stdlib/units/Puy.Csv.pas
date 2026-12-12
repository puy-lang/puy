unit Puy.Csv;

// CSV (RFC 4180) as rows of fields (docs/spec/stdlib/Puy.Csv/README.md): a reader read in
// order, a writer, and the typed conversion of one row to a record or a class through the
// writer and the reader of Puy.Serialization.
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.

interface

uses
  Puy.Serialization,
  System.Classes,
  System.SysUtils;

{$I Puy.Csv/TCsvReader.Interface.inc}
{$I Puy.Csv/TCsvWriter.Interface.inc}
{$I Puy.Csv/TCsvSerial.Interface.inc}
{$I Puy.Csv/TCsv.Interface.inc}

implementation

uses
  System.Math,
  System.NetEncoding,
  System.Rtti;

{$I Puy.Csv/TCsvReader.Implementation.inc}
{$I Puy.Csv/TCsvWriter.Implementation.inc}
{$I Puy.Csv/TCsvSerial.Implementation.inc}
{$I Puy.Csv/TCsv.Implementation.inc}

end.
