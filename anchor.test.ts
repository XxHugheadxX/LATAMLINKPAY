import { PublicKey, SystemProgram, Keypair, ComputeBudgetProgram } from "@solana/web3.js";
import { 
  createMint, 
  getOrCreateAssociatedTokenAccount, 
  mintTo, 
  getAccount, 
  TOKEN_PROGRAM_ID 
} from "@solana/spl-token";
import * as anchor from "@coral-xyz/anchor";

const { connection } = pg;

// 🛡️ ASERCIONES NATIVAS
const eq = (a: any, b: any, msg: string) => { if (a !== b) throw new Error(`❌ Error: ${msg} | Esperaba: ${b}, Recibió: ${a}`); };
const ok = (cond: boolean, msg: string) => { if (!cond) throw new Error(`❌ Error: ${msg}`); };
const fail = (msg: string) => { throw new Error(`❌ Error: ${msg}`); };
const includes = (str: string, sub: string, msg: string) => { if (!str.includes(sub)) throw new Error(`❌ Error: ${msg}`); };

const USDC_DECIMALS = 6;
const toUSDC = (amount: number) => new anchor.BN(amount * (10 ** USDC_DECIMALS));

// ⏱️ RELOJ BASADO EN BLOCKCHAIN (Bypass para el entorno de SolPG sin setTimeout)
const waitForSync = async () => {
  console.log("   Sincronizando nodos de Devnet...");
  for (let i = 0; i < 3; i++) {
    const { blockhash } = await connection.getLatestBlockhash();
    let current = blockhash;
    while (current === blockhash) {
      const res = await connection.getLatestBlockhash();
      current = res.blockhash;
    }
  }
};

const getBalance = async (ata: PublicKey): Promise<number> => {
  try {
    const acc = await getAccount(connection, ata, "confirmed");
    return Number(acc.amount);
  } catch {
    return 0;
  }
};

const modifyComputeUnits = ComputeBudgetProgram.setComputeUnitLimit({ units: 1_000_000 });

describe("LatamLink Pay - POS completo", () => {
  let mint: PublicKey;
  let owner: PublicKey;
  let clientWallet: Keypair;
  let clientTokenAccount: PublicKey;
  let posFeeATA: PublicKey;
  let feeCollectorATA: PublicKey;
  let destWallets: Keypair[] = [];
  let destinations: PublicKey[] = [];
  let merchantPDA: PublicKey;
  let vaultPDA: PublicKey;
  let gasVaultPDA: PublicKey;
  let merchantId: anchor.BN;

  before(async () => {
    owner = pg.wallet.publicKey;
    merchantId = new anchor.BN(Date.now()); // ID Dinámico para entorno limpio
    const program = pg.program;

    mint = await createMint(connection, pg.wallet.keypair, owner, null, USDC_DECIMALS);
    
    clientWallet = Keypair.generate();
    
    const clientATA = await getOrCreateAssociatedTokenAccount(connection, pg.wallet.keypair, mint, clientWallet.publicKey);
    clientTokenAccount = clientATA.address;

    const posATA = await getOrCreateAssociatedTokenAccount(connection, pg.wallet.keypair, mint, owner);
    posFeeATA = posATA.address;
    feeCollectorATA = posATA.address; 

    await mintTo(connection, pg.wallet.keypair, mint, clientTokenAccount, owner, 1_000_000 * (10 ** USDC_DECIMALS));

    for (let i = 0; i < 10; i++) {
      const kp = Keypair.generate();
      destWallets.push(kp);
      const destATA = await getOrCreateAssociatedTokenAccount(connection, pg.wallet.keypair, mint, kp.publicKey);
      destinations.push(destATA.address);
    }

    [merchantPDA] = PublicKey.findProgramAddressSync([Buffer.from("merchant"), owner.toBuffer(), merchantId.toArrayLike(Buffer, "le", 8)], program.programId);
    [vaultPDA] = PublicKey.findProgramAddressSync([Buffer.from("vault"), merchantPDA.toBuffer()], program.programId);
    [gasVaultPDA] = PublicKey.findProgramAddressSync([Buffer.from("gas_vault"), merchantPDA.toBuffer()], program.programId);
  });

  it("1. Inicializa comercio con POS", async () => {
    const program = pg.program;
    const percentages = [50, 50, 0, 0, 0, 0, 0, 0, 0, 0];

    await program.methods
      .initializeMerchant(merchantId, 50, 100, new anchor.BN(10_000), 2, percentages, "caja-1")
      .accounts({
        owner: owner,
        merchant: merchantPDA,
        paymentTokenMint: mint,
        vault: vaultPDA,
        gasVault: gasVaultPDA,
        destination0: destinations[0], destination1: destinations[1], destination2: destinations[2],
        destination3: destinations[3], destination4: destinations[4], destination5: destinations[5],
        destination6: destinations[6], destination7: destinations[7], destination8: destinations[8], destination9: destinations[9],
        tokenProgram: TOKEN_PROGRAM_ID,
        systemProgram: SystemProgram.programId,
      })
      .preInstructions([modifyComputeUnits]) 
      .rpc();

    await waitForSync(); // 🕒 Magia de sincronización blockchain

    const merchant = await program.account.merchant.fetch(merchantPDA);
    ok(merchant.isActive, "El comercio debería estar activo");
    eq(merchant.feeBps, 50, "La comisión de Gas no se guardó correctamente");
    eq(merchant.posFeeBps, 100, "La comisión de POS no se guardó correctamente");
  });

  it("2. Procesa pago de 100 USDC con fees", async () => {
    const program = pg.program;
    const paymentAmount = new anchor.BN(100_000_000); 

    const posBefore = await getBalance(posFeeATA);
    const d1Before = await getBalance(destinations[0]);
    const gasBefore = await getBalance(gasVaultPDA);

    const expectedPosFee = paymentAmount.muln(100).divn(10000); 
    const afterPosFee = paymentAmount.sub(expectedPosFee);
    const expectedGasFee = afterPosFee.muln(50).divn(10000); 
    const distributable = afterPosFee.sub(expectedGasFee);
    const expectedDest1 = distributable.muln(50).divn(100);

    await program.methods
      .pay(paymentAmount)
      .accounts({
        payer: clientWallet.publicKey, 
        payerTokenAccount: clientTokenAccount,
        merchant: merchantPDA,
        paymentTokenMint: mint,
        posFeeDestination: posFeeATA, 
        vault: vaultPDA, gasVault: gasVaultPDA,
        destination0: destinations[0], destination1: destinations[1], destination2: destinations[2],
        destination3: destinations[3], destination4: destinations[4], destination5: destinations[5],
        destination6: destinations[6], destination7: destinations[7], destination8: destinations[8], destination9: destinations[9],
        tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId,
      })
      .preInstructions([modifyComputeUnits])
      .signers([clientWallet]) 
      .rpc();

    await waitForSync(); // 🕒 Magia de sincronización blockchain

    const posAfter = await getBalance(posFeeATA);
    const d1After = await getBalance(destinations[0]);
    const gasAfter = await getBalance(gasVaultPDA);

    eq(posAfter - posBefore, expectedPosFee.toNumber(), "POS Fee incorrecto");
    ok((gasAfter - gasBefore) >= expectedGasFee.toNumber(), "Gas Fee incorrecto");
    eq(d1After - d1Before, expectedDest1.toNumber(), "Distribución incorrecta");
  });

  it("3. Rechaza pago menor al mínimo", async () => {
    const program = pg.program;
    try {
      await program.methods
        .pay(new anchor.BN(1)) 
        .accounts({ 
          payer: clientWallet.publicKey, payerTokenAccount: clientTokenAccount, merchant: merchantPDA, paymentTokenMint: mint,
          posFeeDestination: posFeeATA, vault: vaultPDA, gasVault: gasVaultPDA, 
          destination0: destinations[0], destination1: destinations[1], destination2: destinations[2],
          destination3: destinations[3], destination4: destinations[4], destination5: destinations[5],
          destination6: destinations[6], destination7: destinations[7], destination8: destinations[8], destination9: destinations[9], 
          tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId,
        })
        .signers([clientWallet])
        .rpc();
      fail("La transacción debió fallar por monto mínimo");
    } catch (err: any) {
      includes(err.message, "MinPaymentRequired", "No falló por MinPayment");
    }
  });

  it("4. Rechaza pago con comercio inactivo", async () => {
    const program = pg.program;
    await program.methods.toggleMerchantActive().accounts({ owner, merchant: merchantPDA }).rpc();

    try {
      await program.methods
        .pay(new anchor.BN(50_000_000))
        .accounts({ 
          payer: clientWallet.publicKey, payerTokenAccount: clientTokenAccount, merchant: merchantPDA, paymentTokenMint: mint,
          posFeeDestination: posFeeATA, vault: vaultPDA, gasVault: gasVaultPDA, 
          destination0: destinations[0], destination1: destinations[1], destination2: destinations[2],
          destination3: destinations[3], destination4: destinations[4], destination5: destinations[5],
          destination6: destinations[6], destination7: destinations[7], destination8: destinations[8], destination9: destinations[9], 
          tokenProgram: TOKEN_PROGRAM_ID, systemProgram: SystemProgram.programId,
        })
        .signers([clientWallet])
        .rpc();
      fail("La transacción debió fallar por comercio inactivo");
    } catch (err: any) {
      includes(err.message, "MerchantInactive", "No falló por Inactividad");
    }

    await program.methods.toggleMerchantActive().accounts({ owner, merchant: merchantPDA }).rpc(); 
  });

  it("5. Retira comisiones del gas_vault", async () => {
    const program = pg.program;
    const gasBefore = await getBalance(gasVaultPDA);
    const ownerBefore = await getBalance(feeCollectorATA);

    if (gasBefore > 0) {
      await program.methods
        .withdrawGasFees(new anchor.BN(gasBefore))
        .accounts({ owner, merchant: merchantPDA, gasVault: gasVaultPDA, destination: feeCollectorATA, tokenProgram: TOKEN_PROGRAM_ID })
        .rpc();

      await waitForSync(); // 🕒 Magia de sincronización blockchain

      const gasAfter = await getBalance(gasVaultPDA);
      const ownerAfter = await getBalance(feeCollectorATA);

      eq(gasAfter, 0, "El gas vault debería estar vacío");
      eq(ownerAfter - ownerBefore, gasBefore, "Los fondos no llegaron al colector");
    }
  });

  it("6. Actualiza configuración del comercio", async () => {
    const program = pg.program;
    const percentages = [60, 40, 0, 0, 0, 0, 0, 0, 0, 0];
    
    const newFeeBps = 100;
    const newPosFeeBps = 200;
    const newMinPayment = new anchor.BN(5_000_000); 

    await program.methods
      .updateConfig(newFeeBps, newPosFeeBps, newMinPayment, 2, percentages)
      .accounts({
        owner, merchant: merchantPDA, 
        destination0: destinations[0], destination1: destinations[1], destination2: destinations[2],
        destination3: destinations[3], destination4: destinations[4], destination5: destinations[5],
        destination6: destinations[6], destination7: destinations[7], destination8: destinations[8], destination9: destinations[9],
      })
      .rpc();

    await waitForSync(); // 🕒 Magia de sincronización blockchain

    const merchant = await program.account.merchant.fetch(merchantPDA);
    eq(merchant.feeBps, 100, "La configuración de gas no se actualizó");
    eq(merchant.posFeeBps, 200, "La configuración de POS no se actualizó");
  });
});
