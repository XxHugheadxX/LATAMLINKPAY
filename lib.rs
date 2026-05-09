use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, Token, TokenAccount, Transfer};

declare_id!("GSeGuv2K3meepgSHCehP5jGkRnjRZk96a9vsPSSJ7TjC");

#[program]
pub mod latamlink_pay {
    use super::*;

    pub const MAX_DESTINATIONS: usize = 10;
    pub const MAX_TERMINAL_ID_LEN: usize = 32;

    // 💡 SOLUCIÓN: El String y el Array van al final de los argumentos
    pub fn initialize_merchant(
        ctx: Context<InitializeMerchant>,
        merchant_id: u64,
        fee_bps: u16,
        pos_fee_bps: u16,
        min_payment_amount: u64,
        destinations_count: u8,
        percentages: [u8; 10],
        pos_terminal_id: String, 
    ) -> Result<()> {
        let merchant = &mut ctx.accounts.merchant;

        require!(destinations_count > 0, ErrorCode::DestinationsEmpty);
        require!((destinations_count as usize) <= MAX_DESTINATIONS, ErrorCode::TooManyDestinations);
        require!(fee_bps <= 10_000, ErrorCode::InvalidFee);
        require!(pos_fee_bps <= 10_000, ErrorCode::InvalidFee);
        require!(min_payment_amount > 0, ErrorCode::InvalidMinPayment);
        require!(!pos_terminal_id.is_empty() && pos_terminal_id.len() <= MAX_TERMINAL_ID_LEN, ErrorCode::InvalidParameter);

        let mut sum: u16 = 0;
        for i in 0..destinations_count as usize {
            sum = sum.checked_add(percentages[i] as u16).ok_or(ErrorCode::MathOverflow)?;
        }
        require!(sum == 100, ErrorCode::InvalidPercentages);

        let dest_accounts: [&Account<'_, TokenAccount>; 10] = [
            ctx.accounts.destination_0.as_ref(), ctx.accounts.destination_1.as_ref(),
            ctx.accounts.destination_2.as_ref(), ctx.accounts.destination_3.as_ref(),
            ctx.accounts.destination_4.as_ref(), ctx.accounts.destination_5.as_ref(),
            ctx.accounts.destination_6.as_ref(), ctx.accounts.destination_7.as_ref(),
            ctx.accounts.destination_8.as_ref(), ctx.accounts.destination_9.as_ref(),
        ];

        let mut destinations_list: Vec<Pubkey> = Vec::new();
        let mut percentages_list: Vec<u8> = Vec::new();

        for i in 0..destinations_count as usize {
            let dest = dest_accounts[i].key();
            if destinations_list.contains(&dest) {
                return Err(ErrorCode::DuplicateDestination.into());
            }
            require!(dest != ctx.accounts.vault.key(), ErrorCode::DestinationCannotBeVault);
            require!(dest != ctx.accounts.gas_vault.key(), ErrorCode::DestinationCannotBeGasVault);
            require!(dest_accounts[i].mint == ctx.accounts.payment_token_mint.key(), ErrorCode::InvalidMint);
            destinations_list.push(dest);
            percentages_list.push(percentages[i]);
        }

        merchant.owner = ctx.accounts.owner.key();
        merchant.payment_token_mint = ctx.accounts.payment_token_mint.key();
        merchant.merchant_id = merchant_id;
        merchant.pos_terminal_id = pos_terminal_id;
        merchant.destinations = destinations_list;
        merchant.percentages = percentages_list;
        merchant.fee_bps = fee_bps;
        merchant.pos_fee_bps = pos_fee_bps;
        merchant.min_payment_amount = min_payment_amount;
        merchant.bump = ctx.bumps.merchant;
        merchant.is_active = true;
        merchant.total_payments_received = 0;
        merchant.total_volume = 0;

        emit!(MerchantInitialized {
            merchant: merchant.key(), owner: merchant.owner, merchant_id,
            pos_terminal_id: merchant.pos_terminal_id.clone(),
            destinations_count: merchant.destinations.len() as u8,
            fee_bps, pos_fee_bps, min_payment_amount,
        });
        Ok(())
    }

    pub fn update_config(
        ctx: Context<UpdateConfig>,
        fee_bps: u16,
        pos_fee_bps: u16,
        min_payment_amount: u64,
        destinations_count: u8,
        percentages: [u8; 10],
    ) -> Result<()> {
        let merchant = &mut ctx.accounts.merchant;
        require!(destinations_count > 0, ErrorCode::DestinationsEmpty);
        require!((destinations_count as usize) <= MAX_DESTINATIONS, ErrorCode::TooManyDestinations);
        require!(fee_bps <= 10_000, ErrorCode::InvalidFee);
        require!(pos_fee_bps <= 10_000, ErrorCode::InvalidFee);
        require!(min_payment_amount > 0, ErrorCode::InvalidMinPayment);

        let mut sum: u16 = 0;
        for i in 0..destinations_count as usize {
            sum = sum.checked_add(percentages[i] as u16).ok_or(ErrorCode::MathOverflow)?;
        }
        require!(sum == 100, ErrorCode::InvalidPercentages);

        let dest_accounts: [&Account<'_, TokenAccount>; 10] = [
            ctx.accounts.destination_0.as_ref(), ctx.accounts.destination_1.as_ref(),
            ctx.accounts.destination_2.as_ref(), ctx.accounts.destination_3.as_ref(),
            ctx.accounts.destination_4.as_ref(), ctx.accounts.destination_5.as_ref(),
            ctx.accounts.destination_6.as_ref(), ctx.accounts.destination_7.as_ref(),
            ctx.accounts.destination_8.as_ref(), ctx.accounts.destination_9.as_ref(),
        ];

        for i in 0..destinations_count as usize {
            for j in (i + 1)..destinations_count as usize {
                require!(dest_accounts[i].key() != dest_accounts[j].key(), ErrorCode::DuplicateDestination);
            }
        }

        let mut destinations_list: Vec<Pubkey> = Vec::new();
        let mut percentages_list: Vec<u8> = Vec::new();
        for i in 0..destinations_count as usize {
            require!(dest_accounts[i].mint == merchant.payment_token_mint.key(), ErrorCode::InvalidMint);
            destinations_list.push(dest_accounts[i].key());
            percentages_list.push(percentages[i]);
        }

        merchant.destinations = destinations_list;
        merchant.percentages = percentages_list;
        merchant.fee_bps = fee_bps;
        merchant.pos_fee_bps = pos_fee_bps;
        merchant.min_payment_amount = min_payment_amount;

        emit!(ConfigUpdated {
            merchant: merchant.key(), destinations_count: merchant.destinations.len() as u8,
            fee_bps, pos_fee_bps, min_payment_amount,
        });
        Ok(())
    }

    pub fn toggle_merchant_active(ctx: Context<ToggleMerchantActive>) -> Result<()> {
        ctx.accounts.merchant.is_active = !ctx.accounts.merchant.is_active;
        Ok(())
    }

    pub fn pay(ctx: Context<Pay>, amount: u64) -> Result<()> {
        let merchant = &ctx.accounts.merchant;
        require!(merchant.is_active, ErrorCode::MerchantInactive);
        require!(amount > 0, ErrorCode::InvalidAmount);
        require!(amount >= merchant.min_payment_amount, ErrorCode::MinPaymentRequired);

        let dest_count = merchant.destinations.len();
        let dest_accounts: [&Account<'_, TokenAccount>; 10] = [
            ctx.accounts.destination_0.as_ref(), ctx.accounts.destination_1.as_ref(),
            ctx.accounts.destination_2.as_ref(), ctx.accounts.destination_3.as_ref(),
            ctx.accounts.destination_4.as_ref(), ctx.accounts.destination_5.as_ref(),
            ctx.accounts.destination_6.as_ref(), ctx.accounts.destination_7.as_ref(),
            ctx.accounts.destination_8.as_ref(), ctx.accounts.destination_9.as_ref(),
        ];

        for i in 0..dest_count {
            require!(dest_accounts[i].key() == merchant.destinations[i], ErrorCode::InvalidDestinationAccount);
            require!(dest_accounts[i].mint == merchant.payment_token_mint, ErrorCode::InvalidMint);
            require!(dest_accounts[i].key() != ctx.accounts.vault.key(), ErrorCode::DestinationCannotBeVault);
            require!(dest_accounts[i].key() != ctx.accounts.gas_vault.key(), ErrorCode::DestinationCannotBeGasVault);
        }

        let pos_fee = (amount as u128).checked_mul(merchant.pos_fee_bps as u128).ok_or(ErrorCode::MathOverflow)?.checked_div(10_000).ok_or(ErrorCode::MathOverflow)? as u64;

        if pos_fee > 0 {
            token::transfer(
                CpiContext::new(ctx.accounts.token_program.to_account_info(), Transfer {
                    from: ctx.accounts.payer_token_account.to_account_info(),
                    to: ctx.accounts.pos_fee_destination.to_account_info(),
                    authority: ctx.accounts.payer.to_account_info(),
                }),
                pos_fee,
            )?;
        }

        let amount_after_pos_fee = amount.checked_sub(pos_fee).ok_or(ErrorCode::MathOverflow)?;
        let gas_fee = (amount_after_pos_fee as u128).checked_mul(merchant.fee_bps as u128).ok_or(ErrorCode::MathOverflow)?.checked_div(10_000).ok_or(ErrorCode::MathOverflow)? as u64;
        let amount_after_all_fees = amount_after_pos_fee.checked_sub(gas_fee).ok_or(ErrorCode::MathOverflow)?;

        token::transfer(
            CpiContext::new(ctx.accounts.token_program.to_account_info(), Transfer {
                from: ctx.accounts.payer_token_account.to_account_info(),
                to: ctx.accounts.vault.to_account_info(),
                authority: ctx.accounts.payer.to_account_info(),
            }),
            amount_after_pos_fee,
        )?;

        let merchant_seeds = &[b"merchant", merchant.owner.as_ref(), &merchant.merchant_id.to_le_bytes(), &[merchant.bump]];
        let signer_seeds = &[&merchant_seeds[..]];

        if gas_fee > 0 {
            token::transfer(
                CpiContext::new_with_signer(ctx.accounts.token_program.to_account_info(), Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.gas_vault.to_account_info(),
                    authority: ctx.accounts.merchant.to_account_info(),
                }, signer_seeds),
                gas_fee,
            )?;
        }

        let mut total_distributed: u64 = 0;
        let mut split_amounts: Vec<u64> = Vec::with_capacity(dest_count);

        for i in 0..dest_count {
            let split_amount = (amount_after_all_fees as u128).checked_mul(merchant.percentages[i] as u128).ok_or(ErrorCode::MathOverflow)?.checked_div(100).ok_or(ErrorCode::MathOverflow)? as u64;
            if split_amount > 0 {
                token::transfer(
                    CpiContext::new_with_signer(ctx.accounts.token_program.to_account_info(), Transfer {
                        from: ctx.accounts.vault.to_account_info(),
                        to: dest_accounts[i].to_account_info(),
                        authority: ctx.accounts.merchant.to_account_info(),
                    }, signer_seeds),
                    split_amount,
                )?;
            }
            total_distributed = total_distributed.checked_add(split_amount).ok_or(ErrorCode::MathOverflow)?;
            split_amounts.push(split_amount);
        }

        let dust = amount_after_all_fees.checked_sub(total_distributed).ok_or(ErrorCode::MathOverflow)?;
        if dust > 0 {
            token::transfer(
                CpiContext::new_with_signer(ctx.accounts.token_program.to_account_info(), Transfer {
                    from: ctx.accounts.vault.to_account_info(),
                    to: ctx.accounts.gas_vault.to_account_info(),
                    authority: ctx.accounts.merchant.to_account_info(),
                }, signer_seeds),
                dust,
            )?;
        }

        let merchant = &mut ctx.accounts.merchant;
        merchant.total_payments_received = merchant.total_payments_received.checked_add(1).ok_or(ErrorCode::MathOverflow)?;
        merchant.total_volume = merchant.total_volume.checked_add(amount).ok_or(ErrorCode::MathOverflow)?;

        emit!(PaymentProcessed {
            merchant: merchant.key(), payer: ctx.accounts.payer.key(), pos_terminal_id: merchant.pos_terminal_id.clone(),
            amount, pos_fee, gas_fee, dust, split_amounts, timestamp: Clock::get()?.unix_timestamp,
        });
        Ok(())
    }

    pub fn withdraw_gas_fees(ctx: Context<WithdrawGasFees>, amount: u64) -> Result<()> {
        let merchant = &ctx.accounts.merchant;
        require!(amount > 0, ErrorCode::InvalidAmount);
        require!(ctx.accounts.gas_vault.amount >= amount, ErrorCode::InsufficientGasVaultBalance);
        let merchant_seeds = &[b"merchant", merchant.owner.as_ref(), &merchant.merchant_id.to_le_bytes(), &[merchant.bump]];
        let signer_seeds = &[&merchant_seeds[..]];
        token::transfer(
            CpiContext::new_with_signer(ctx.accounts.token_program.to_account_info(), Transfer {
                from: ctx.accounts.gas_vault.to_account_info(),
                to: ctx.accounts.destination.to_account_info(),
                authority: ctx.accounts.merchant.to_account_info(),
            }, signer_seeds),
            amount,
        )?;
        emit!(GasFeesWithdrawn { merchant: merchant.key(), owner: ctx.accounts.owner.key(), amount, timestamp: Clock::get()?.unix_timestamp });
        Ok(())
    }
}

#[derive(Accounts)]
#[instruction(merchant_id: u64)]
pub struct InitializeMerchant<'info> {
    #[account(mut)] pub owner: Signer<'info>,
    #[account(init, payer = owner, space = 8 + Merchant::INIT_SPACE, seeds = [b"merchant", owner.key().as_ref(), &merchant_id.to_le_bytes()], bump)]
    pub merchant: Box<Account<'info, Merchant>>,
    pub payment_token_mint: Account<'info, Mint>,
    #[account(init, payer = owner, token::mint = payment_token_mint, token::authority = merchant, seeds = [b"vault", merchant.key().as_ref()], bump)]
    pub vault: Box<Account<'info, TokenAccount>>,
    #[account(init, payer = owner, token::mint = payment_token_mint, token::authority = merchant, seeds = [b"gas_vault", merchant.key().as_ref()], bump)]
    pub gas_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_0: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_1: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_2: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_3: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_4: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_5: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_6: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_7: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_8: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_9: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct UpdateConfig<'info> {
    pub owner: Signer<'info>,
    #[account(mut, has_one = owner)] pub merchant: Box<Account<'info, Merchant>>,
    #[account(mut)] pub destination_0: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_1: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_2: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_3: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_4: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_5: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_6: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_7: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_8: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_9: Box<Account<'info, TokenAccount>>,
}

#[derive(Accounts)]
pub struct ToggleMerchantActive<'info> {
    pub owner: Signer<'info>,
    #[account(mut, has_one = owner)] pub merchant: Account<'info, Merchant>,
}

#[derive(Accounts)]
pub struct Pay<'info> {
    #[account(mut)] pub payer: Signer<'info>,
    #[account(mut, constraint = payer_token_account.owner == payer.key() @ ErrorCode::Unauthorized, constraint = payer_token_account.mint == payment_token_mint.key() @ ErrorCode::InvalidMint)]
    pub payer_token_account: Account<'info, TokenAccount>,
    #[account(mut)] pub merchant: Box<Account<'info, Merchant>>,
    #[account(address = merchant.payment_token_mint @ ErrorCode::InvalidMint)]
    pub payment_token_mint: Account<'info, Mint>,
    #[account(mut, constraint = pos_fee_destination.owner == merchant.owner @ ErrorCode::Unauthorized, constraint = pos_fee_destination.mint == payment_token_mint.key() @ ErrorCode::InvalidMint)]
    pub pos_fee_destination: Account<'info, TokenAccount>,
    #[account(mut, seeds = [b"vault", merchant.key().as_ref()], bump)] pub vault: Box<Account<'info, TokenAccount>>,
    #[account(mut, seeds = [b"gas_vault", merchant.key().as_ref()], bump)] pub gas_vault: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_0: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_1: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_2: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_3: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_4: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_5: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_6: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_7: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_8: Box<Account<'info, TokenAccount>>,
    #[account(mut)] pub destination_9: Box<Account<'info, TokenAccount>>,
    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct WithdrawGasFees<'info> {
    pub owner: Signer<'info>,
    #[account(has_one = owner)] pub merchant: Account<'info, Merchant>,
    #[account(mut, seeds = [b"gas_vault", merchant.key().as_ref()], bump)] pub gas_vault: Account<'info, TokenAccount>,
    #[account(mut, constraint = destination.owner == owner.key() @ ErrorCode::Unauthorized, constraint = destination.mint == merchant.payment_token_mint @ ErrorCode::InvalidMint)]
    pub destination: Account<'info, TokenAccount>,
    pub token_program: Program<'info, Token>,
}

#[account]
#[derive(InitSpace)]
pub struct Merchant {
    pub owner: Pubkey,
    pub payment_token_mint: Pubkey,
    pub merchant_id: u64,
    #[max_len(MAX_TERMINAL_ID_LEN)] pub pos_terminal_id: String,
    #[max_len(MAX_DESTINATIONS)] pub destinations: Vec<Pubkey>,
    #[max_len(MAX_DESTINATIONS)] pub percentages: Vec<u8>,
    pub fee_bps: u16,
    pub pos_fee_bps: u16,
    pub min_payment_amount: u64,
    pub bump: u8,
    pub is_active: bool,
    pub total_payments_received: u64,
    pub total_volume: u64,
}

#[event] pub struct MerchantInitialized { pub merchant: Pubkey, pub owner: Pubkey, pub merchant_id: u64, pub pos_terminal_id: String, pub destinations_count: u8, pub fee_bps: u16, pub pos_fee_bps: u16, pub min_payment_amount: u64 }
#[event] pub struct ConfigUpdated { pub merchant: Pubkey, pub destinations_count: u8, pub fee_bps: u16, pub pos_fee_bps: u16, pub min_payment_amount: u64 }
#[event] pub struct PaymentProcessed { pub merchant: Pubkey, pub payer: Pubkey, pub pos_terminal_id: String, pub amount: u64, pub pos_fee: u64, pub gas_fee: u64, pub dust: u64, pub split_amounts: Vec<u64>, pub timestamp: i64 }
#[event] pub struct GasFeesWithdrawn { pub merchant: Pubkey, pub owner: Pubkey, pub amount: u64, pub timestamp: i64 }

#[error_code]
pub enum ErrorCode {
    #[msg("Porcentajes no suman 100")] InvalidPercentages,
    #[msg("Fee > 100%")] InvalidFee,
    #[msg("Pago menor al mínimo")] MinPaymentRequired,
    #[msg("No autorizado")] Unauthorized,
    #[msg("Destinos/porcentajes no coinciden")] DestinationsCountMismatch,
    #[msg("Destinos vacíos")] DestinationsEmpty,
    #[msg("Máximo 10 destinos")] TooManyDestinations,
    #[msg("Cuenta destino inválida")] InvalidDestinationAccount,
    #[msg("Mint incorrecto")] InvalidMint,
    #[msg("Destino no puede ser vault")] DestinationCannotBeVault,
    #[msg("Destino no puede ser gas vault")] DestinationCannotBeGasVault,
    #[msg("Fondos insuficientes")] InsufficientGasVaultBalance,
    #[msg("Destinos duplicados")] DuplicateDestination,
    #[msg("Monto mínimo inválido")] InvalidMinPayment,
    #[msg("Monto inválido")] InvalidAmount,
    #[msg("Comercio inactivo")] MerchantInactive,
    #[msg("Error aritmético")] MathOverflow,
    #[msg("Parámetro inválido")] InvalidParameter,
}
