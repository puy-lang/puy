program IsolateCaptureTypes;

// E0790 (isolates.md 2.3): an anonymous method converted to `TIsolateProc` / `TIsolateFunc<T>`
// captures a variable whose type cannot be passed to another isolate, with the path to the type
// that cannot be passed. Transferable types, global variables and the variables of an anonymous
// method written inside it are not reported.

uses
  System.SysUtils, System.Generics.Collections, Puy.Isolates;

type
  TCustomer = class
  end;
  TLine = record
    Qty: Integer;
    Customer: TCustomer;
  end;
  TOrder = record
    Id: Integer;
    Items: TArray<TLine>;
  end;
  TColor = (Red, Green);
  TPoint = record
    X, Y: Double;
    Tags: array[0..1] of string;
    Colors: set of TColor;
  end;
  // A record reached again through its own elements is decided by its other fields
  TTree = record
    Name: string;
    Children: TArray<TTree>;
  end;

var
  Counter: Integer;

procedure Start(const P: TIsolateProc);
begin
end;

procedure Main;
var
  Order: TOrder;
  List: TList<Integer>;
  Intf: IInterface;
  Proc: TProc;
  Ok: TPoint;
  Name: string;
  Err: Exception;
  Info: PTypeInfo;
  Shared: TShared<TPoint>;
  F: TIsolateFunc<Integer>;
  Tree: TTree;
begin
  Order := Default(TOrder);
  List := nil;
  Intf := nil;
  Proc := nil;
  Ok := Default(TPoint);
  Name := 'n';
  Err := nil;
  Info := TypeInfo(Integer);
  Shared := Default(TShared<TPoint>);
  Tree := Default(TTree);
  Start(
    procedure
    begin
      WriteLn(Order.Id, List.Count);
      WriteLn(Name, Ok.X:0:1, Err = nil, Info <> nil, Shared.IsEmpty, Tree.Name);
      Counter := Counter + 1;
    end);
  F := function: Integer
    begin
      if Intf <> nil then
        Proc();
      Result := 0;
    end;
  // The anonymous method inside captures `Inner` of the outer one: a variable of the new isolate
  Start(
    procedure
    var
      Inner: TList<Integer>;
    begin
      Inner := nil;
      Proc := nil;
      var Q: TProc := procedure begin WriteLn(Inner = nil, Order.Id) end;
      Q();
    end);
end;

begin
  Main;
end.
