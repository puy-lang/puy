program IsolateChannelTypes;

// A TChannel<T> passed to another isolate is checked by its type argument (isolates.md 14.1):
// E0790 for a captured channel whose values cannot be passed, with the path through `<T>`, and
// E0794 for a channel as the result of an isolate. A channel of strings, records of them or
// channels passes; Send and Receive are not checked.

uses
  System.SysUtils, Puy.Isolates;

type
  TCustomer = class
  end;
  TLine = record
    Name: string;
    Customer: TCustomer;
  end;

procedure Main;
var
  Words: TChannel<string>;
  Nested: TChannel<TChannel<Integer>>;
  Objects: TChannel<TCustomer>;
  Lines: TChannel<TLine>;
begin
  Words := TChannel<string>.Create;
  Nested := TChannel<TChannel<Integer>>.Create;
  Objects := TChannel<TCustomer>.Create;
  Lines := TChannel<TLine>.Create;
  TIsolate.Run(
    procedure
    begin
      Words.Send('a');
      Nested.Receive.Send(1);
      Objects.Send(nil);
      Lines.Receive;
    end);
  TIsolate.Run<TChannel<TCustomer>>(
    function: TChannel<TCustomer>
    begin
      Result := nil;
    end);
end;

begin
  Main;
end.
