# Mainnet deployment

Deploy Solvent to Stellar **mainnet** (Public Global Stellar Network). Same
contract, constructor pins, and proof path as testnet — only the network,
funding, and verifier differ.

## What only you can do (external prerequisites)

These need real-world resources, so the scripts can't do them for you:

1. **A funded mainnet account.** Generate a key and fund it with real XLM:
   ```bash
   stellar keys generate solvent-mainnet
   stellar keys address  solvent-mainnet   # send XLM here
   ```
2. **A mainnet RISC Zero Groth16 verifier.** Find Nethermind's canonical mainnet
   deployment for the current protocol, or deploy your own from
   <https://github.com/NethermindEth/stellar-risc0-verifier>. Put its contract id
   in `VERIFIER_ID`.
3. **Confirm the on-chain ZK verification protocol is live on mainnet.** Groth16 /
   bn254 / Poseidon verification landed in Protocol 25 ("X-Ray"). The contract
   deploys regardless, but `submit` only works once the verifier path is live on
   mainnet — verify before claiming production readiness.

## Steps

```bash
cp scripts/deployments.mainnet.env.example scripts/deployments.mainnet.env
# edit scripts/deployments.mainnet.env: STELLAR_SOURCE, VERIFIER_ID, RESERVES_FILE, PROVER

scripts/mainnet/deploy.sh                       # deploys the verifier contract (pins admin/verifier/image_id)
STELLAR_NETWORK=mainnet scripts/gate/deploy_gate.sh   # deploys the RWA/stablecoin gate against it
```

Then register the deployed contract on the backend custodian (`contract_id`,
`network=mainnet`) and produce a real attestation with `scripts/reprove_submit.sh`
pointed at the mainnet env.

## Safety

- `deploy.sh` reads a **separate** env file and **refuses to run with placeholder
  values** or an unfunded/missing key, and requires you to type `mainnet` to
  confirm spending real XLM.
- The live `scripts/deployments.mainnet.env` is gitignored — it is the most likely
  secret-leak vector. Never commit it.
