program NilTypecast;

// `nil` converted explicitly to a reference type (semantics.md 2.5): a class, an interface, a
// class reference, a dynamic array, a procedural type and a method reference type. The result
// has the type written, so it picks an overload by that type and can be assigned or compared.

type
  TA = class
  end;
  TB = class
  end;
  TAClass = class of TA;
  IFoo = interface
    ['{6B1C2F0E-2D4A-4C61-9A3E-6E2F7C1D9B10}']
  end;
  IBar = interface
    ['{0C9E3B57-8F1A-4D2B-A6C4-3F5E1A7B2D80}']
  end;
  TInts = array of Integer;
  TStrs = array of string;
  TProc0 = procedure;
  TObjProc = procedure of object;

procedure Show(X: TA); overload;
begin
  WriteLn('TA ', Assigned(X));
end;

procedure Show(X: TB); overload;
begin
  WriteLn('TB ', Assigned(X));
end;

procedure ShowIntf(X: IFoo); overload;
begin
  WriteLn('IFoo ', Assigned(X));
end;

procedure ShowIntf(X: IBar); overload;
begin
  WriteLn('IBar ', Assigned(X));
end;

procedure ShowArr(const X: TInts); overload;
begin
  WriteLn('TInts ', Length(X));
end;

procedure ShowArr(const X: TStrs); overload;
begin
  WriteLn('TStrs ', Length(X));
end;

var
  A: TA;
  C: TAClass;
  F: IFoo;
  I: TInts;
  P: TProc0;
  M: TObjProc;
begin
  A := TA(nil);
  WriteLn(Assigned(A));
  WriteLn(A = TA(nil));
  C := TAClass(nil);
  WriteLn(Assigned(C));
  F := IFoo(nil);
  WriteLn(Assigned(F));
  I := TInts(nil);
  WriteLn(Length(I));
  P := TProc0(nil);
  WriteLn(Assigned(P));
  M := TObjProc(nil);
  WriteLn(Assigned(M));
  Show(TA(nil));
  Show(TB(nil));
  ShowIntf(IFoo(nil));
  ShowIntf(IBar(nil));
  ShowArr(TInts(nil));
  ShowArr(TStrs(nil));
end.
