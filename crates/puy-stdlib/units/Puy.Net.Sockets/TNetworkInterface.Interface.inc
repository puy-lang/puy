type
  // An address of a network interface and the length of its subnet's prefix in bits.
  TInterfaceAddress = record
    Address: TIPAddress;
    PrefixLength: Integer;
  end;

  // A network interface of the machine as it was when All was called.
  TNetworkInterface = record
    // The connection name on Windows (`Ethernet`), which the user can change
    Name: string;
    Index: Integer;
    Addresses: TArray<TInterfaceAddress>;
    // Whether it can carry traffic now, as far as the OS tells: enabled is not enough
    IsUp: Boolean;
    IsLoopback: Boolean;
    // In the order of Index, with the interfaces that have no address or are not up.
    class function All: TArray<TNetworkInterface>; static;
  end;
