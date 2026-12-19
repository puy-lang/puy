// The signatures of tickets (docs/spec/stdlib/Puy.Net.AuthTickets/README.md 3): a signer has
// the name of its algorithm and of its key, and the checker picks it by that pair, never by
// what a ticket asks for.

type
  IAuthTicketSigner = interface
    // The name of the algorithm: 'hs256', 'hs384', 'hs512', 'ed25519' or 'x-…' (1 to 16 of
    // a-z, 0-9 and '-')
    function Algorithm: string;
    // The name of the key (1 to 32 of A-Z, a-z, 0-9, '_' and '-')
    function KeyId: string;
    // False for a signer that can only check (an Ed25519 public key)
    function CanSign: Boolean;
    function Sign(const Data: TBytes): TBytes;
    // The implementation compares in constant time
    function Verify(const Data, Signature: TBytes): Boolean;
  end;

  // Makes the standard signers.
  TAuthTicketSigners = record
  public
    // HMAC-SHA2 with a key of at least 32 bytes, from which the ticket's own key is derived
    // with HKDF.
    class function Hmac(
      Algorithm: THashAlgorithm;
      const KeyId: string;
      const Key: TBytes
    ): IAuthTicketSigner; static;
    class function Ed25519(
      const KeyId: string;
      const Key: TSigningKey
    ): IAuthTicketSigner; overload; static;
    class function Ed25519(
      const KeyId: string;
      const Key: TVerifyingKey
    ): IAuthTicketSigner; overload; static;
  end;
