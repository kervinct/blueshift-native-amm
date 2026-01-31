use constant_product_curve::{ConstantProduct, LiquidityPair};
use pinocchio::{
    AccountView, Address, ProgramResult,
    cpi::{Seed, Signer},
    error::ProgramError,
    sysvars::{Sysvar, clock::Clock},
};
use pinocchio_token::{instructions::Transfer, state::TokenAccount};

use crate::helpers::{AccountCheck, ProgramAccount};

pub struct SwapAccounts<'a> {
    pub user: &'a AccountView,
    pub user_x_ata: &'a AccountView,
    pub user_y_ata: &'a AccountView,
    pub vault_x: &'a AccountView,
    pub vault_y: &'a AccountView,
    pub config: &'a AccountView,
    pub token_program: &'a AccountView,
}
impl<'a> TryFrom<&'a [AccountView]> for SwapAccounts<'a> {
    type Error = ProgramError;
    fn try_from(accounts: &'a [AccountView]) -> Result<Self, Self::Error> {
        let [
            user,
            user_x_ata,
            user_y_ata,
            vault_x,
            vault_y,
            config,
            token_program,
        ] = accounts
        else {
            return Err(ProgramError::NotEnoughAccountKeys);
        };
        ProgramAccount::check(config)?;

        let config_data = crate::state::Config::load(config)?;
        if config_data
            .state()
            .ne(&(crate::state::AmmState::Initialized as u8))
        {
            return Err(ProgramError::InvalidAccountData);
        }

        crate::helpers::TokenAccount::check(vault_x)?;
        if Address::find_program_address(
            &[
                config.address().as_ref(),
                token_program.address().as_ref(),
                config_data.mint_x().as_ref(),
            ],
            &pinocchio_associated_token_account::ID,
        )
        .0
        .ne(vault_x.address())
        {
            return Err(ProgramError::InvalidArgument);
        }
        crate::helpers::TokenAccount::check(vault_y)?;
        if Address::find_program_address(
            &[
                config.address().as_ref(),
                token_program.address().as_ref(),
                config_data.mint_y().as_ref(),
            ],
            &pinocchio_associated_token_account::ID,
        )
        .0
        .ne(vault_y.address())
        {
            return Err(ProgramError::InvalidArgument);
        }

        Ok(Self {
            user,
            user_x_ata,
            user_y_ata,
            vault_x,
            vault_y,
            config,
            token_program,
        })
    }
}

#[repr(C, packed)]
pub struct SwapInstructionData {
    pub is_x: bool,
    pub amount: u64,
    pub min: u64,
    pub expiration: i64,
}
impl<'a> TryFrom<&'a [u8]> for SwapInstructionData {
    type Error = ProgramError;
    fn try_from(data: &'a [u8]) -> Result<Self, Self::Error> {
        if data.len() < size_of::<Self>() {
            return Err(ProgramError::InvalidInstructionData);
        }
        let is_x = !matches!(data[0], 0);
        let amount = data[1..9]
            .try_into()
            .map(u64::from_le_bytes)
            .map_err(|_| ProgramError::InvalidInstructionData)
            .and_then(|n| {
                (n > 0)
                    .then_some(n)
                    .ok_or(ProgramError::InvalidInstructionData)
            })?;
        let min = data[9..17]
            .try_into()
            .map(u64::from_le_bytes)
            .map_err(|_| ProgramError::InvalidInstructionData)
            .and_then(|n| {
                (n > 0)
                    .then_some(n)
                    .ok_or(ProgramError::InvalidInstructionData)
            })?;
        let expiration = data[17..25]
            .try_into()
            .map(i64::from_le_bytes)
            .map_err(|_| ProgramError::InvalidInstructionData)?;
        let now = Clock::get()?.unix_timestamp;
        if now.ge(&expiration) {
            return Err(ProgramError::InvalidInstructionData);
        }
        Ok(Self {
            is_x,
            amount,
            min,
            expiration,
        })
    }
}

pub struct Swap<'a> {
    pub accounts: SwapAccounts<'a>,
    pub instruction_data: SwapInstructionData,
}
impl<'a> TryFrom<(&'a [u8], &'a [AccountView])> for Swap<'a> {
    type Error = ProgramError;
    fn try_from((data, accounts): (&'a [u8], &'a [AccountView])) -> Result<Self, Self::Error> {
        let accounts = SwapAccounts::try_from(accounts)?;
        let instruction_data = SwapInstructionData::try_from(data)?;
        Ok(Self {
            accounts,
            instruction_data,
        })
    }
}
impl<'a> Swap<'a> {
    pub const DISCRIMINATOR: &'a u8 = &3;
    pub fn process(&mut self) -> ProgramResult {
        let config_data = crate::state::Config::load(self.accounts.config)?;
        let vault_x = unsafe { TokenAccount::from_account_view_unchecked(self.accounts.vault_x)? };
        let vault_y = unsafe { TokenAccount::from_account_view_unchecked(self.accounts.vault_y)? };

        let mut curve = ConstantProduct::init(
            vault_x.amount(),
            vault_y.amount(),
            vault_x.amount(),
            config_data.fee(),
            None,
        )
        .map_err(|_| ProgramError::Custom(1))?;
        let p = match self.instruction_data.is_x {
            true => LiquidityPair::X,
            false => LiquidityPair::Y,
        };
        let swap_result = curve
            .swap(p, self.instruction_data.amount, self.instruction_data.min)
            .map_err(|_| ProgramError::Custom(1))?;
        if swap_result.deposit == 0 || swap_result.withdraw == 0 {
            return Err(ProgramError::InvalidArgument);
        }

        let seed_binding = config_data.seed().to_le_bytes();
        let config_bump = config_data.config_bump();
        let seeds = [
            Seed::from(b"config"),
            Seed::from(seed_binding.as_ref()),
            Seed::from(config_data.mint_x().as_ref()),
            Seed::from(config_data.mint_y().as_ref()),
            Seed::from(config_bump.as_ref()),
        ];
        let signers = [Signer::from(&seeds)];

        if self.instruction_data.is_x {
            Transfer {
                from: self.accounts.user_x_ata,
                to: self.accounts.vault_x,
                authority: self.accounts.user,
                amount: swap_result.deposit,
            }
            .invoke()?;
            Transfer {
                from: self.accounts.vault_y,
                to: self.accounts.user_y_ata,
                authority: self.accounts.config,
                amount: swap_result.withdraw,
            }
            .invoke_signed(&signers)?;
        } else {
            Transfer {
                from: self.accounts.user_y_ata,
                to: self.accounts.vault_y,
                authority: self.accounts.user,
                amount: swap_result.deposit,
            }
            .invoke()?;
            Transfer {
                from: self.accounts.vault_x,
                to: self.accounts.user_x_ata,
                authority: self.accounts.config,
                amount: swap_result.withdraw,
            }
            .invoke_signed(&signers)?
        }
        Ok(())
    }
}
