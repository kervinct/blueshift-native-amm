// according to mint_lp amounts, deposit mint_x and mint_y token
// calc deposit amount, check if amount beyond the max_x and max_y
// mint correct amount mint_lp token to user ata
use crate::helpers::{AccountCheck, ProgramAccount};
use constant_product_curve::ConstantProduct;
use pinocchio::{
    AccountView, Address, ProgramResult,
    cpi::{Seed, Signer},
    error::ProgramError,
    sysvars::{Sysvar, clock::Clock},
};
use pinocchio_token::{
    instructions::{MintTo, Transfer},
    state::{Mint, TokenAccount},
};

pub struct DepositAccounts<'a> {
    pub user: &'a AccountView,
    pub mint_lp: &'a AccountView,
    pub vault_x: &'a AccountView,
    pub vault_y: &'a AccountView,
    pub user_x_ata: &'a AccountView,
    pub user_y_ata: &'a AccountView,
    pub user_lp_ata: &'a AccountView,
    pub config: &'a AccountView,
    pub token_program: &'a AccountView,
}
impl<'a> TryFrom<&'a [AccountView]> for DepositAccounts<'a> {
    type Error = ProgramError;
    fn try_from(accounts: &'a [AccountView]) -> Result<Self, Self::Error> {
        let [
            user,
            mint_lp,
            vault_x,
            vault_y,
            user_x_ata,
            user_y_ata,
            user_lp_ata,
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
            mint_lp,
            vault_x,
            vault_y,
            user_x_ata,
            user_y_ata,
            user_lp_ata,
            config,
            token_program,
        })
    }
}

#[repr(C, packed)]
pub struct DepositInstructionData {
    pub amount: u64,
    pub max_x: u64,
    pub max_y: u64,
    pub expiration: i64,
}

impl TryFrom<&[u8]> for DepositInstructionData {
    type Error = ProgramError;
    fn try_from(data: &[u8]) -> Result<Self, Self::Error> {
        if data.len() < size_of::<Self>() {
            return Err(ProgramError::InvalidInstructionData);
        }
        let amount = data[0..8]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)
            .map(u64::from_le_bytes)
            .and_then(|n| {
                (n > 0)
                    .then_some(n)
                    .ok_or(ProgramError::InvalidInstructionData)
            })?;
        let max_x = data[8..16]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)
            .map(u64::from_le_bytes)
            .and_then(|n| {
                (n > 0)
                    .then_some(n)
                    .ok_or(ProgramError::InvalidInstructionData)
            })?;
        let max_y = data[16..24]
            .try_into()
            .map_err(|_| ProgramError::InvalidInstructionData)
            .map(u64::from_le_bytes)
            .and_then(|n| {
                (n > 0)
                    .then_some(n)
                    .ok_or(ProgramError::InvalidInstructionData)
            })?;
        let expiration = i64::from_le_bytes(
            data[24..32]
                .try_into()
                .map_err(|_| ProgramError::InvalidInstructionData)?,
        );

        let now = Clock::get()?.unix_timestamp;
        if now.ge(&expiration) {
            return Err(ProgramError::InvalidInstructionData);
        }

        Ok(Self {
            amount,
            max_x,
            max_y,
            expiration,
        })
    }
}

pub struct Deposit<'a> {
    pub accounts: DepositAccounts<'a>,
    pub instruction_data: DepositInstructionData,
}
impl<'a> TryFrom<(&'a [u8], &'a [AccountView])> for Deposit<'a> {
    type Error = ProgramError;
    fn try_from((data, accounts): (&'a [u8], &'a [AccountView])) -> Result<Self, Self::Error> {
        let accounts = DepositAccounts::try_from(accounts)?;
        let instruction_data = DepositInstructionData::try_from(data)?;

        Ok(Self {
            accounts,
            instruction_data,
        })
    }
}
impl<'a> Deposit<'a> {
    pub const DISCRIMINATOR: &'a u8 = &1;
    pub fn process(&mut self) -> ProgramResult {
        let config_data = crate::state::Config::load(self.accounts.config)?;
        let mint_lp = unsafe { Mint::from_account_view_unchecked(self.accounts.mint_lp)? };
        let vault_x = unsafe { TokenAccount::from_account_view_unchecked(self.accounts.vault_x)? };
        let vault_y = unsafe { TokenAccount::from_account_view_unchecked(self.accounts.vault_y)? };

        let (x, y) = match mint_lp.supply() == 0 && vault_x.amount() == 0 && vault_y.amount() == 0 {
            true => (self.instruction_data.max_x, self.instruction_data.max_y),
            false => {
                let amounts = ConstantProduct::xy_deposit_amounts_from_l(
                    vault_x.amount(),
                    vault_y.amount(),
                    mint_lp.supply(),
                    self.instruction_data.amount,
                    6,
                )
                .map_err(|_| ProgramError::InvalidArgument)?;
                (amounts.x, amounts.y)
            }
        };
        if !(x <= self.instruction_data.max_x && y <= self.instruction_data.max_y) {
            return Err(ProgramError::InvalidArgument);
        }

        Transfer {
            from: self.accounts.user_x_ata,
            to: self.accounts.vault_x,
            authority: self.accounts.user,
            amount: x,
        }
        .invoke()?;
        Transfer {
            from: self.accounts.user_y_ata,
            to: self.accounts.vault_y,
            authority: self.accounts.user,
            amount: y,
        }
        .invoke()?;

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
        MintTo {
            mint: self.accounts.mint_lp,
            account: self.accounts.user_lp_ata,
            mint_authority: self.accounts.config,
            amount: self.instruction_data.amount,
        }
        .invoke_signed(&signers)?;
        Ok(())
    }
}
