program EventStreamWriter;

// The bytes TEventStreamWriter writes: the fields of an event and their order, the lines of
// the data and of a comment (CR LF, CR and LF), empty values, one write per event, and the
// argument checks, which write nothing.
uses
  System.SysUtils, System.Classes, Puy.Net.EventStream;

type
  // Counts the writes and shows the bytes, line ends made visible
  TShowStream = class(TStream)
  public
    Writes: Integer;
    function Read(var Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; override;
    function Seek(const Offset: Int64; Origin: TSeekOrigin): Int64; override;
  end;

function TShowStream.Read(var Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Result := 0;
end;

function TShowStream.Seek(const Offset: Int64; Origin: TSeekOrigin): Int64;
begin
  Result := 0;
end;

function TShowStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Inc(Writes);
  var Text := TEncoding.UTF8.GetString(Buffer, Offset, Count);
  WriteLn('write ', Writes, ': ', Text.Replace(#10, '\n'));
  Result := Count;
end;

begin
  var Stream := TShowStream.Create;
  var Writer := TEventStreamWriter.Create(Stream);

  WriteLn('-- data only');
  Writer.Send('hello');
  WriteLn('-- all the fields');
  var E := TServerSentEvent.Create('payload', 'update', '42');
  E.Retry := 2500;
  Writer.Send(E);
  WriteLn('-- the lines of the data');
  Writer.Send('one'#13#10'two'#13'three'#10'four');
  Writer.Send('trailing'#10);
  Writer.Send(#10'leading');
  WriteLn('-- empty data, spaces kept');
  Writer.Send('');
  Writer.Send('  two spaces', ' spaced', ' id');
  WriteLn('-- retry 0, and the Retry of Create');
  E := TServerSentEvent.Create('r');
  E.Retry := 0;
  Writer.Send(E);
  WriteLn('Create leaves Retry at ', TServerSentEvent.Create('x').Retry);
  WriteLn('-- non-ASCII');
  Writer.Send('日本語 ✓', 'ünïcode', 'id-é');
  WriteLn('-- comments');
  Writer.Comment('keep-alive');
  Writer.Comment('');
  Writer.Comment('a'#13#10'b');

  WriteLn('-- argument checks');
  var Before := Stream.Writes;
  try
    Writer.Send('x', 'a'#10'b');
  except
    on Ex: EArgumentException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  try
    Writer.Send('x', 'a'#13);
  except
    on Ex: EArgumentException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  try
    Writer.Send('x', '', '1'#13'2');
  except
    on Ex: EArgumentException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  try
    Writer.Send('x', '', '1'#0'2');
  except
    on Ex: EArgumentException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  E := TServerSentEvent.Create('x');
  E.Retry := -2;
  try
    Writer.Send(E);
  except
    on Ex: EArgumentOutOfRangeException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
  WriteLn('writes after the checks: ', Stream.Writes - Before);
  try
    TEventStreamWriter.Create(nil);
  except
    on Ex: EArgumentNilException do
      WriteLn(Ex.ClassName, ': ', Ex.Message);
  end;
end.
