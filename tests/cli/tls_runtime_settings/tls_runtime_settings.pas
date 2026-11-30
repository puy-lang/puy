program TlsRuntimeSettings;

// Valid TLS runtime settings let the program start and read the process-wide trust.
uses Puy.Net.Tls;

begin
  var Trust := TTlsTrust.Default;
  TTlsTrust.SetDefault(Trust);
  WriteLn('started');
end.
