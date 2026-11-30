type
  ESocketError = class(EInOutError);

  TDns = record
    class function Resolve(const Host: string): TArray<TIPAddress>; static;
  end;
